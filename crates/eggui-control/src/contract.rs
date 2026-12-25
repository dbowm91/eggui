//! The backend-neutral control-plane contract checks.
//!
//! Both backend runners execute this exact named list, opening and closing a
//! fresh control plane for every check.

use std::{future::Future, pin::Pin};

use super::*;

type CheckFuture<'a> = Pin<Box<dyn Future<Output = ()> + Send + 'a>>;
type Check = for<'a> fn(&'a ControlStore) -> CheckFuture<'a>;

pub(crate) struct ContractPlane {
    store: ControlStore,
    close: Pin<Box<dyn Future<Output = ()> + Send + 'static>>,
}

impl ContractPlane {
    pub(crate) fn new<F>(store: ControlStore, close: F) -> Self
    where
        F: Future<Output = ()> + Send + 'static,
    {
        Self {
            store,
            close: Box::pin(close),
        }
    }
}

fn account(username: &str, hash: &str) -> Account {
    let now = now_ms();
    Account {
        id: format!("id-{username}"),
        username: username.to_owned(),
        display_name: username.to_owned(),
        password_hash: hash.to_owned(),
        role: "admin".into(),
        role_id: "admin".into(),
        state: "active".into(),
        data_root: String::new(),
        disabled_at_ms: None,
        must_change_password: true,
        created_at_ms: now,
        updated_at_ms: now,
        last_login_at_ms: None,
    }
}

async fn sessions(store: &ControlStore, count: usize) {
    let hash = password::hash_password("admin").unwrap();
    store
        .insert_account(&account("admin", &hash))
        .await
        .unwrap();
    let now = now_ms();
    for index in 0..count {
        store
            .insert_session(&Session {
                id: format!("session-{index}"),
                account_id: "id-admin".into(),
                token_hash: format!("hash-{index}"),
                created_at_ms: now + index as i64,
                last_seen_at_ms: now,
                expires_at_ms: now + 60_000,
                revoked_at_ms: None,
                user_agent: None,
                source_addr: None,
            })
            .await
            .unwrap();
    }
}

fn check_a_tick_claims_only_due_rows_and_an_expired_lease_is_reclaimable(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        store
            .insert_account(&account("alpha", "hash"))
            .await
            .unwrap();
        store
            .insert_account(&account("beta", "hash"))
            .await
            .unwrap();
        let now = now_ms();
        // Only alpha is due; beta is parked a day out.
        store
            .upsert_schedule("id-alpha", "tasks", now - 1, now)
            .await
            .unwrap();
        store
            .upsert_schedule("id-beta", "tasks", now + 86_400_000, now)
            .await
            .unwrap();

        let claimed = store
            .claim_due_schedules(
                vec!["tasks".to_string()],
                "owner-a".into(),
                now,
                now + 60_000,
                10,
            )
            .await
            .unwrap();
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].account_id, "id-alpha");

        // A second tick cannot claim the same row while its lease is live, so the
        // same occurrence is never claimed twice.
        let second = store
            .claim_due_schedules(
                vec!["tasks".to_string()],
                "owner-b".into(),
                now + 1,
                now + 60_001,
                10,
            )
            .await
            .unwrap();
        assert!(second.is_empty());

        // After the lease expires a crashed owner's row is claimable again.
        let expired = now + 60_001;
        let third = store
            .claim_due_schedules(
                vec!["tasks".to_string()],
                "owner-b".into(),
                expired,
                expired + 60_000,
                10,
            )
            .await
            .unwrap();
        assert_eq!(third.len(), 1);
        assert_eq!(third[0].account_id, "id-alpha");
    })
}

fn check_advancing_clears_the_lease_and_a_stale_owner_cannot_advance_it(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        store
            .insert_account(&account("alpha", "hash"))
            .await
            .unwrap();
        let now = now_ms();
        store
            .upsert_schedule("id-alpha", "tasks", now - 1, now)
            .await
            .unwrap();
        let claimed = store
            .claim_due_schedules(
                vec!["tasks".to_string()],
                "owner-a".into(),
                now,
                now + 60_000,
                10,
            )
            .await
            .unwrap();
        assert_eq!(claimed.len(), 1);

        assert!(
            store
                .advance_schedule("id-alpha", "tasks", "owner-a", now + 3_600_000, now)
                .await
                .unwrap()
        );
        // A stale owner whose lease is gone cannot advance the row a second time.
        assert!(
            !store
                .advance_schedule("id-alpha", "tasks", "owner-a", now + 7_200_000, now)
                .await
                .unwrap()
        );

        // The advanced row is no longer due, so the next tick claims nothing.
        let next = store
            .claim_due_schedules(
                vec!["tasks".to_string()],
                "owner-b".into(),
                now + 1,
                now + 60_001,
                10,
            )
            .await
            .unwrap();
        assert!(next.is_empty());
    })
}

fn check_a_failed_tick_releases_its_lease_and_is_retried_immediately(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        store
            .insert_account(&account("alpha", "hash"))
            .await
            .unwrap();
        let now = now_ms();
        store
            .upsert_schedule("id-alpha", "tasks", now - 1, now)
            .await
            .unwrap();
        store
            .claim_due_schedules(
                vec!["tasks".to_string()],
                "owner-a".into(),
                now,
                now + 60_000,
                10,
            )
            .await
            .unwrap();
        assert!(
            store
                .release_schedule("id-alpha", "tasks", "owner-a", now)
                .await
                .unwrap()
        );
        let retried = store
            .claim_due_schedules(
                vec!["tasks".to_string()],
                "owner-b".into(),
                now + 1,
                now + 60_001,
                10,
            )
            .await
            .unwrap();
        assert_eq!(retried.len(), 1);
    })
}

fn check_a_new_account_is_seeded_with_one_due_row_per_kind_and_reseeding_keeps_it(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        store
            .insert_account(&account("alpha", "hash"))
            .await
            .unwrap();
        let now = now_ms();
        let kinds = SCHEDULE_KINDS
            .iter()
            .map(|kind| kind.to_string())
            .collect::<Vec<_>>();
        let all = store
            .claim_due_schedules(kinds, "owner-a".into(), now + 1, now + 60_001, 32)
            .await
            .unwrap();
        assert_eq!(all.len(), 6);
        for row in &all {
            store
                .release_schedule(&row.account_id, &row.kind, "owner-a", now)
                .await
                .unwrap();
        }

        // Re-seeding must not move an existing due instant, or the seeding pass
        // would re-run work that is already scheduled.
        store
            .upsert_schedule("id-alpha", "tasks", now + 86_400_000, now)
            .await
            .unwrap();
        store.seed_account_schedules("id-alpha", now).await.unwrap();
        let due = store
            .claim_due_schedules(
                vec!["tasks".to_string()],
                "owner-b".into(),
                now + 1,
                now + 60_001,
                10,
            )
            .await
            .unwrap();
        assert!(due.is_empty());
    })
}

fn check_a_disabled_account_is_skipped_without_starving_the_others(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        store
            .insert_account(&account("alpha", "hash"))
            .await
            .unwrap();
        let mut disabled = account("beta", "hash");
        disabled.state = "disabled".into();
        disabled.disabled_at_ms = Some(now_ms());
        store.insert_account(&disabled).await.unwrap();
        let now = now_ms();
        let claimed = store
            .claim_due_schedules(
                vec!["tasks".to_string()],
                "owner-a".into(),
                now + 1,
                now + 60_001,
                10,
            )
            .await
            .unwrap();
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].account_id, "id-alpha");
    })
}

fn check_content_schema_counts_separate_current_lagging_and_unknown(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        store
            .insert_account(&account("alpha", "hash"))
            .await
            .unwrap();
        store
            .insert_account(&account("beta", "hash"))
            .await
            .unwrap();
        store
            .insert_account(&account("gamma", "hash"))
            .await
            .unwrap();

        // Nothing has been opened, so all three are unknown rather than lagging.
        assert_eq!(
            store.content_schema_counts(23).await.unwrap(),
            ContentSchemaCounts {
                current: 0,
                lagging: 0,
                unknown: 3
            }
        );

        store
            .record_content_schema("id-alpha", 23, now_ms())
            .await
            .unwrap();
        store
            .record_content_schema("id-beta", 22, now_ms())
            .await
            .unwrap();
        assert_eq!(
            store.content_schema_counts(23).await.unwrap(),
            ContentSchemaCounts {
                current: 1,
                lagging: 1,
                unknown: 1
            }
        );

        let lagging = store.lagging_content_accounts(23).await.unwrap();
        assert_eq!(lagging.len(), 1);
        assert_eq!(lagging[0].username, "beta");
        assert_eq!(lagging[0].content_schema_version, 22);
    })
}

fn check_a_fresh_database_has_no_accounts_and_reports_its_schema_version(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        assert_eq!(store.account_count().await.unwrap(), 0);
        assert_eq!(
            store.schema_version().await.unwrap(),
            CONTROL_SCHEMA_VERSION
        );
    })
}

fn check_an_account_round_trips_and_is_found_by_username_and_id(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        let hash = password::hash_password("admin").unwrap();
        let mut account = account("admin", &hash);
        account.data_root = "configured/admin-root".into();
        store.insert_account(&account).await.unwrap();
        assert_eq!(store.account_count().await.unwrap(), 1);
        let found = store.account_by_username("admin").await.unwrap().unwrap();
        assert_eq!(found.id, "id-admin");
        assert!(found.must_change_password);
        assert_eq!(found.role, "admin");
        assert_eq!(found.data_root, "configured/admin-root");
        assert_eq!(found.disabled_at_ms, None);
        let by_id = store.account_by_id("id-admin").await.unwrap().unwrap();
        assert_eq!(by_id.username, "admin");
        assert!(
            store
                .account_by_username("missing")
                .await
                .unwrap()
                .is_none()
        );
    })
}

fn check_a_duplicate_username_is_refused(store: &ControlStore) -> CheckFuture<'_> {
    Box::pin(async move {
        let hash = password::hash_password("admin").unwrap();
        store
            .insert_account(&account("admin", &hash))
            .await
            .unwrap();
        let second = store.insert_account(&account("admin", &hash)).await;
        assert!(second.is_err());
    })
}

fn check_a_revocation_moves_the_session_epoch_once(store: &ControlStore) -> CheckFuture<'_> {
    Box::pin(async move {
        sessions(store, 3).await;
        assert_eq!(store.session_epoch().await.unwrap(), 0);
        // Revoking a session that is already revoked is not a new fact, so
        // it does not clear every other node's cache.
        store.revoke_session("session-0", 10).await.unwrap();
        assert_eq!(store.session_epoch().await.unwrap(), 1);
        store.revoke_session("session-0", 11).await.unwrap();
        assert_eq!(store.session_epoch().await.unwrap(), 1);
        assert_eq!(
            store
                .revoke_other_sessions("id-admin", Some("session-2"), 20)
                .await
                .unwrap(),
            1
        );
        assert_eq!(store.session_epoch().await.unwrap(), 2);
        assert!(
            store
                .logout_session_audited("session-2", Some("id-admin"), None, 30)
                .await
                .unwrap()
        );
        assert_eq!(store.session_epoch().await.unwrap(), 3);
        store.bump_session_epoch().await.unwrap();
        assert_eq!(store.session_epoch().await.unwrap(), 4);
    })
}

fn check_the_epoch_is_at_zero_on_a_fresh_control_plane(store: &ControlStore) -> CheckFuture<'_> {
    Box::pin(async move {
        assert_eq!(store.session_epoch().await.unwrap(), 0);
    })
}

fn check_the_bucket_allows_the_burst_then_refuses_and_refills(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        assert!(
            store
                .charge_rate_bucket("account:a", 60, 2, 1_000)
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            store
                .charge_rate_bucket("account:a", 60, 2, 1_000)
                .await
                .unwrap()
                .is_some()
        );
        assert_eq!(
            store
                .charge_rate_bucket("account:a", 60, 2, 1_000)
                .await
                .unwrap(),
            None
        );
        // Sixty requests a minute is one a second, and the burst is two.
        assert_eq!(
            store
                .charge_rate_bucket("account:a", 60, 2, 1_500)
                .await
                .unwrap(),
            None
        );
        assert!(
            store
                .charge_rate_bucket("account:a", 60, 2, 2_000)
                .await
                .unwrap()
                .is_some()
        );
        assert_eq!(
            store
                .charge_rate_bucket("account:a", 60, 2, 2_000)
                .await
                .unwrap(),
            None
        );
    })
}

fn check_concurrent_bucket_charges_do_not_double_spend(store: &ControlStore) -> CheckFuture<'_> {
    Box::pin(async move {
        assert_eq!(
            store
                .charge_rate_bucket("account:race", 0, 2, 5_000)
                .await
                .unwrap(),
            Some(1_000)
        );
        let (first, second) = tokio::join!(
            store.charge_rate_bucket("account:race", 0, 2, 5_000),
            store.charge_rate_bucket("account:race", 0, 2, 5_000),
        );
        let first = first.unwrap();
        let second = second.unwrap();
        assert_eq!(first.is_some() as u8 + second.is_some() as u8, 1);
        assert!(first == Some(0) || second == Some(0));
    })
}

fn check_the_stream_cap_counts_nodes_and_a_killed_nodes_lease_expires(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        sessions(store, 0).await;
        assert!(
            store
                .acquire_stream_lease("id-admin", "node-a", 2, 30_000, 1_000)
                .await
                .unwrap()
        );
        assert!(
            store
                .acquire_stream_lease("id-admin", "node-b", 2, 60_000, 1_000)
                .await
                .unwrap()
        );
        assert!(
            !store
                .acquire_stream_lease("id-admin", "node-a", 2, 30_000, 1_000)
                .await
                .unwrap(),
            "the third stream exceeds the installation cap of two"
        );
        // node-a is killed at the first instant and never heartbeats, while
        // node-b's lease is renewed past it: at 30_001 only node-a's slot is
        // reaped, so a third node takes the freed slot and only that one.
        assert!(
            store
                .acquire_stream_lease("id-admin", "node-c", 2, 61_000, 30_001)
                .await
                .unwrap(),
            "the killed node's slot expired, so a third is inside the cap"
        );
        assert!(
            !store
                .acquire_stream_lease("id-admin", "node-c", 2, 61_000, 30_001)
                .await
                .unwrap()
        );
    })
}

fn check_the_heartbeat_extends_this_nodes_leases_and_reaps_expired_rows(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        sessions(store, 0).await;
        assert!(
            store
                .acquire_stream_lease("id-admin", "node-a", 1, 31_000, 1_000)
                .await
                .unwrap()
        );
        assert_eq!(
            store
                .heartbeat_stream_leases("node-a", 46_000, 16_000)
                .await
                .unwrap(),
            1
        );
        assert!(
            !store
                .acquire_stream_lease("id-admin", "node-b", 1, 32_000, 31_500)
                .await
                .unwrap(),
            "the heartbeated lease is still live"
        );
        // The heartbeat is missed past the lease, so the row is reaped.
        assert_eq!(
            store
                .heartbeat_stream_leases("node-a", 62_000, 47_000)
                .await
                .unwrap(),
            0
        );
        assert!(
            store
                .acquire_stream_lease("id-admin", "node-b", 1, 62_000, 47_000)
                .await
                .unwrap(),
            "a missed heartbeat frees the slot"
        );
    })
}

fn check_account_roots_and_disable_state_round_trip_and_filter_service_accounts(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        let hash = password::hash_password("account password").unwrap();
        store
            .insert_account(&account("admin", &hash))
            .await
            .unwrap();
        store.insert_account(&account("user", &hash)).await.unwrap();

        let initial = store.account_by_id("id-admin").await.unwrap().unwrap();
        assert_eq!(
            initial.data_root,
            default_data_root(store.local_root(), "id-admin")
        );
        store
            .set_data_root("id-admin", "/custom/accounts/admin")
            .await
            .unwrap();
        assert_eq!(
            store
                .account_by_username("admin")
                .await
                .unwrap()
                .unwrap()
                .data_root,
            "/custom/accounts/admin"
        );
        assert!(store.set_data_root("id-admin", "").await.is_err());
        assert!(store.set_data_root("missing", "/new/root").await.is_err());

        store.set_disabled_at("id-admin", Some(123)).await.unwrap();
        assert_eq!(
            store
                .account_by_id("id-admin")
                .await
                .unwrap()
                .unwrap()
                .disabled_at_ms,
            Some(123)
        );
        let serviceable = store.accounts_to_service().await.unwrap();
        assert_eq!(serviceable.len(), 1);
        assert_eq!(serviceable[0].id, "id-user");

        store.set_disabled_at("id-admin", None).await.unwrap();
        store.set_state("id-admin", "disabled", 200).await.unwrap();
        let disabled = store.account_by_id("id-admin").await.unwrap().unwrap();
        assert_eq!(disabled.state, "disabled");
        assert_eq!(disabled.disabled_at_ms, Some(200));
        assert_eq!(store.accounts_to_service().await.unwrap().len(), 1);

        store.set_state("id-admin", "active", 300).await.unwrap();
        let active = store.account_by_id("id-admin").await.unwrap().unwrap();
        assert_eq!(active.state, "active");
        assert_eq!(active.disabled_at_ms, None);
        assert_eq!(store.accounts_to_service().await.unwrap().len(), 2);
    })
}

fn check_a_session_round_trips_by_token_hash_and_can_be_revoked(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        let hash = password::hash_password("admin").unwrap();
        store
            .insert_account(&account("admin", &hash))
            .await
            .unwrap();
        let now = now_ms();
        let token = token::generate_session_token();
        let session = Session {
            id: "session-1".into(),
            account_id: "id-admin".into(),
            token_hash: token::hash_session_token(&token),
            created_at_ms: now,
            last_seen_at_ms: now,
            expires_at_ms: now + 60_000,
            revoked_at_ms: None,
            user_agent: Some("test".into()),
            source_addr: Some("127.0.0.1".into()),
        };
        store.insert_session(&session).await.unwrap();
        let found = store
            .session_by_token_hash(&session.token_hash)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(found.id, "session-1");
        assert_eq!(found.account_id, "id-admin");
        assert_eq!(store.active_session_count("id-admin").await.unwrap(), 1);
        store.revoke_session("session-1", now).await.unwrap();
        let revoked = store
            .session_by_token_hash(&session.token_hash)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(revoked.revoked_at_ms, Some(now));
        assert_eq!(store.active_session_count("id-admin").await.unwrap(), 0);
    })
}

fn check_revoking_other_sessions_keeps_the_named_one(store: &ControlStore) -> CheckFuture<'_> {
    Box::pin(async move {
        let hash = password::hash_password("admin").unwrap();
        store
            .insert_account(&account("admin", &hash))
            .await
            .unwrap();
        let now = now_ms();
        for index in 0..3 {
            let token = token::generate_session_token();
            store
                .insert_session(&Session {
                    id: format!("session-{index}"),
                    account_id: "id-admin".into(),
                    token_hash: token::hash_session_token(&token),
                    created_at_ms: now + index,
                    last_seen_at_ms: now,
                    expires_at_ms: now + 60_000,
                    revoked_at_ms: None,
                    user_agent: None,
                    source_addr: None,
                })
                .await
                .unwrap();
        }
        let revoked = store
            .revoke_other_sessions("id-admin", Some("session-1"), now)
            .await
            .unwrap();
        assert_eq!(revoked, 2);
        assert_eq!(store.active_session_count("id-admin").await.unwrap(), 1);
    })
}

fn check_expired_sessions_are_removed(store: &ControlStore) -> CheckFuture<'_> {
    Box::pin(async move {
        let hash = password::hash_password("admin").unwrap();
        store
            .insert_account(&account("admin", &hash))
            .await
            .unwrap();
        let now = now_ms();
        let token = token::generate_session_token();
        store
            .insert_session(&Session {
                id: "session-old".into(),
                account_id: "id-admin".into(),
                token_hash: token::hash_session_token(&token),
                created_at_ms: now,
                last_seen_at_ms: now,
                expires_at_ms: now - 1,
                revoked_at_ms: None,
                user_agent: None,
                source_addr: None,
            })
            .await
            .unwrap();
        assert_eq!(store.delete_expired_sessions(now).await.unwrap(), 1);
        assert_eq!(store.active_session_count("id-admin").await.unwrap(), 0);
    })
}

fn check_the_oldest_sessions_are_listed_first_for_the_session_cap(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        let hash = password::hash_password("admin").unwrap();
        store
            .insert_account(&account("admin", &hash))
            .await
            .unwrap();
        let now = now_ms();
        for index in 0..3 {
            let token = token::generate_session_token();
            store
                .insert_session(&Session {
                    id: format!("session-{index}"),
                    account_id: "id-admin".into(),
                    token_hash: token::hash_session_token(&token),
                    created_at_ms: now + index,
                    last_seen_at_ms: now,
                    expires_at_ms: now + 60_000,
                    revoked_at_ms: None,
                    user_agent: None,
                    source_addr: None,
                })
                .await
                .unwrap();
        }
        let oldest = store.oldest_live_sessions("id-admin", 2).await.unwrap();
        assert_eq!(oldest.len(), 2);
        assert_eq!(oldest[0].id, "session-0");
        assert_eq!(oldest[1].id, "session-1");
    })
}

fn check_server_settings_round_trip(store: &ControlStore) -> CheckFuture<'_> {
    Box::pin(async move {
        assert_eq!(store.server_setting("public_url").await.unwrap(), None);
        store
            .set_server_setting("public_url", "https://eggui.example")
            .await
            .unwrap();
        assert_eq!(
            store.server_setting("public_url").await.unwrap().as_deref(),
            Some("https://eggui.example")
        );
        store
            .set_server_setting("public_url", "https://other.example")
            .await
            .unwrap();
        assert_eq!(
            store.server_setting("public_url").await.unwrap().as_deref(),
            Some("https://other.example")
        );
    })
}

fn check_builtin_roles_are_seeded_with_explicit_permission_sets(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        let roles = store.list_roles().await.unwrap();
        let admin = roles.iter().find(|role| role.name == "admin").unwrap();
        let user = roles.iter().find(|role| role.name == "user").unwrap();
        assert!(admin.builtin);
        assert!(admin.permissions.contains(&"accounts.read".to_owned()));
        assert_eq!(admin.permissions.len(), 22);
        assert!(user.builtin);
        assert_eq!(user.permissions.len(), 10);
        assert!(!user.permissions.contains(&"accounts.read".to_owned()));
    })
}

fn check_the_last_enabled_admin_cannot_be_demoted_or_disabled(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        store
            .insert_account(&account("admin", "test-hash"))
            .await
            .unwrap();
        let demote = store
            .update_account_audited("id-admin", Some("user"), None, None, None, now_ms())
            .await;
        assert_eq!(demote.unwrap_err().0, "last_admin");
        let disable = store
            .update_account_audited("id-admin", None, Some("disabled"), None, None, now_ms())
            .await;
        assert_eq!(disable.unwrap_err().0, "last_admin");
        let admin = store.account_by_id("id-admin").await.unwrap().unwrap();
        assert_eq!(
            (admin.role.as_str(), admin.state.as_str()),
            ("admin", "active")
        );
    })
}

fn check_stale_role_updates_are_rejected_without_changing_the_role(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        let now = now_ms();
        let role = Role {
            id: "role-custom".into(),
            name: "custom".into(),
            builtin: false,
            permissions: vec!["chat.use".into()],
            created_at_ms: now,
            updated_at_ms: now,
            member_count: 0,
        };
        store.create_role(role, None, None).await.unwrap();
        let result = store
            .update_role(
                "role-custom",
                "renamed",
                vec!["chat.use".into()],
                now - 1,
                now + 1,
                None,
                None,
            )
            .await;
        assert_eq!(result.unwrap_err().0, "conflict");
        let current = store
            .list_roles()
            .await
            .unwrap()
            .into_iter()
            .find(|role| role.id == "role-custom")
            .unwrap();
        assert_eq!(current.name, "custom");
        assert_eq!(current.updated_at_ms, now);
    })
}

fn check_audited_admin_transitions_are_recorded_without_credentials(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        let actor = account("admin", "stored-admin-hash");
        store.insert_account(&actor).await.unwrap();
        let mut worker = account("worker", "worker-password-hash");
        worker.role = "user".into();
        worker.role_id = "user".into();
        store
            .insert_account_audited(&worker, Some(&actor.id), Some("192.0.2.4"))
            .await
            .unwrap();
        let now = now_ms();
        let role = Role {
            id: "role-custom".into(),
            name: "custom".into(),
            builtin: false,
            permissions: vec!["chat.use".into()],
            created_at_ms: now,
            updated_at_ms: now,
            member_count: 0,
        };
        store
            .create_role(role, Some(&actor.id), Some("192.0.2.4"))
            .await
            .unwrap();
        store
            .update_role(
                "role-custom",
                "custom",
                vec!["chat.use".into()],
                now,
                now + 1,
                Some(&actor.id),
                Some("192.0.2.4"),
            )
            .await
            .unwrap();
        store
            .update_account_audited(
                "id-worker",
                Some("custom"),
                Some("disabled"),
                Some(&actor.id),
                Some("192.0.2.4"),
                now + 2,
            )
            .await
            .unwrap();
        store
            .reset_password_audited(
                "id-worker",
                "replacement-password-hash",
                Some(&actor.id),
                Some("192.0.2.4"),
                now + 3,
            )
            .await
            .unwrap();
        store
            .set_server_setting_audited(
                "registration_policy",
                "closed",
                Some(&actor.id),
                Some("192.0.2.4"),
                now + 4,
            )
            .await
            .unwrap();
        let session = Session {
            id: "session-audit".into(),
            account_id: actor.id.clone(),
            token_hash: "secret-session-token-hash".into(),
            created_at_ms: now + 5,
            last_seen_at_ms: now + 5,
            expires_at_ms: now + 60_000,
            revoked_at_ms: None,
            user_agent: Some("test-agent".into()),
            source_addr: Some("192.0.2.4".into()),
        };
        store
            .insert_session_audited(&session, Some("192.0.2.4"))
            .await
            .unwrap();
        store
            .logout_session_audited(&session.id, Some(&actor.id), Some("192.0.2.4"), now + 6)
            .await
            .unwrap();
        let rows = store.list_audit(None, None, None, 500).await.unwrap();
        let actions: Vec<_> = rows.iter().map(|row| row.action.as_str()).collect();
        for action in [
            "account.create",
            "role.create",
            "role.update",
            "account.disable",
            "password.reset",
            "server.settings.write",
            "login",
            "logout",
        ] {
            assert!(
                actions.contains(&action),
                "missing audit action {action:?}: {actions:?}"
            );
        }
        assert!(
            rows.iter()
                .all(|row| row.actor_account_id.as_deref() == Some(actor.id.as_str()))
        );
        assert!(
            rows.iter()
                .all(|row| row.source_addr.as_deref() == Some("192.0.2.4"))
        );
        for row in rows {
            let detail = row.detail_json.unwrap_or_default();
            assert!(!detail.contains("stored-admin-hash"));
            assert!(!detail.contains("worker-password-hash"));
            assert!(!detail.contains("replacement-password-hash"));
            assert!(!detail.contains("secret-session-token-hash"));
        }
    })
}

fn check_a_role_with_an_unknown_permission_name_is_refused(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        let now = now_ms();
        let result = store
            .create_role(
                Role {
                    id: "role-custom".into(),
                    name: "custom".into(),
                    builtin: false,
                    permissions: vec!["not.a.permission".into()],
                    created_at_ms: now,
                    updated_at_ms: now,
                    member_count: 0,
                },
                None,
                None,
            )
            .await;
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("unknown_permission")
        );
    })
}

fn check_h026_keyset_pages_and_batched_queue_helpers_preserve_live_leases(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        let now = now_ms();
        for (username, created_at_ms) in [("alpha", now - 2), ("beta", now - 1), ("gamma", now)] {
            let mut row = account(username, "hash");
            row.created_at_ms = created_at_ms;
            store.insert_account(&row).await.unwrap();
        }
        let first = store.list_accounts_page(2, None).await.unwrap();
        assert_eq!(
            first
                .items
                .iter()
                .map(|row| row.username.as_str())
                .collect::<Vec<_>>(),
            vec!["alpha", "beta"]
        );
        let cursor = first
            .next_cursor
            .expect("the first account page has a continuation");
        let second = store.list_accounts_page(2, Some(&cursor)).await.unwrap();
        assert_eq!(
            second
                .items
                .iter()
                .map(|row| row.username.as_str())
                .collect::<Vec<_>>(),
            vec!["gamma"]
        );
        assert!(second.next_cursor.is_none());

        store.register_node(&node("node-a", 1)).await.unwrap();
        store.register_node(&node("node-b", 1)).await.unwrap();
        store
            .place_account("id-alpha", "node-a", None, now)
            .await
            .unwrap();
        store
            .place_account("id-beta", "node-b", None, now)
            .await
            .unwrap();
        store
            .place_account("id-gamma", "node-a", None, now)
            .await
            .unwrap();
        let placements = store.list_placements_page(1, None).await.unwrap();
        assert_eq!(placements.items.len(), 1);
        assert_eq!(placements.items[0].account_id, "id-alpha");
        assert!(placements.next_cursor.is_some());
        let by_node = store.placement_count_by_node().await.unwrap();
        assert_eq!(by_node.get("node-a"), Some(&2));
        assert_eq!(store.placement_count_for_node("node-b").await.unwrap(), 1);

        let item = WorkItem {
            id: "batch-live".into(),
            kind: "tasks".into(),
            account_id: "id-alpha".into(),
            node_id: "node-a".into(),
            due_at_ms: now - 1,
            state: WorkItemState::Queued,
            attempts: 0,
            lease_owner: None,
            lease_until_ms: None,
            payload_json: None,
            last_error: None,
            updated_at_ms: now,
        };
        store
            .enqueue_work_items(std::slice::from_ref(&item))
            .await
            .unwrap();
        let claimed = store
            .claim_work_items("node-a", "owner-a", &["tasks".into()], 1, now, 1_000)
            .await
            .unwrap();
        assert_eq!(claimed.len(), 1);
        let mut replacement = item.clone();
        replacement.due_at_ms = now + 99_000;
        store.enqueue_work_items(&[replacement]).await.unwrap();
        let live = store
            .work_items_by_ids(&["batch-live".into()])
            .await
            .unwrap();
        assert_eq!(live[0].state, WorkItemState::Leased);
        assert_eq!(live[0].attempts, 1);
        assert_eq!(live[0].lease_owner.as_deref(), Some("owner-a"));
        assert_eq!(
            store
                .queue_depth_for_node("node-a", now)
                .await
                .unwrap()
                .iter()
                .find(|row| row.kind == "tasks")
                .unwrap()
                .leased,
            1
        );
        assert!(
            store
                .queue_depth_for_node("node-b", now)
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            store
                .leased_kinds_with_live_lease("node-a", now)
                .await
                .unwrap(),
            vec!["tasks"]
        );
        assert!(
            store
                .leased_kinds_with_live_lease("node-a", now + 1_001)
                .await
                .unwrap()
                .is_empty()
        );

        for (id, state) in [
            ("old-done", WorkItemState::Done),
            ("old-cancelled", WorkItemState::Cancelled),
            ("old-failed", WorkItemState::Failed),
        ] {
            store
                .enqueue_work_item(&WorkItem {
                    id: id.into(),
                    kind: "tasks".into(),
                    account_id: "id-alpha".into(),
                    node_id: "node-a".into(),
                    due_at_ms: now - 10_000,
                    state,
                    attempts: 0,
                    lease_owner: None,
                    lease_until_ms: None,
                    payload_json: None,
                    last_error: None,
                    updated_at_ms: now - 10_000,
                })
                .await
                .unwrap();
        }
        assert_eq!(
            store
                .delete_terminal_work_items("node-a", now - 1_000, 1)
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            store
                .delete_terminal_work_items("node-a", now - 1_000, 10)
                .await
                .unwrap(),
            1
        );
        let leftovers = store
            .work_items_by_ids(&[
                "old-done".into(),
                "old-cancelled".into(),
                "old-failed".into(),
            ])
            .await
            .unwrap();
        assert_eq!(leftovers.len(), 1);
        assert_eq!(leftovers[0].id, "old-failed");
    })
}

const CHECKS: &[(&str, Check)] = &[
    (
        "a_tick_claims_only_due_rows_and_an_expired_lease_is_reclaimable",
        check_a_tick_claims_only_due_rows_and_an_expired_lease_is_reclaimable,
    ),
    (
        "advancing_clears_the_lease_and_a_stale_owner_cannot_advance_it",
        check_advancing_clears_the_lease_and_a_stale_owner_cannot_advance_it,
    ),
    (
        "a_failed_tick_releases_its_lease_and_is_retried_immediately",
        check_a_failed_tick_releases_its_lease_and_is_retried_immediately,
    ),
    (
        "a_new_account_is_seeded_with_one_due_row_per_kind_and_reseeding_keeps_it",
        check_a_new_account_is_seeded_with_one_due_row_per_kind_and_reseeding_keeps_it,
    ),
    (
        "a_disabled_account_is_skipped_without_starving_the_others",
        check_a_disabled_account_is_skipped_without_starving_the_others,
    ),
    (
        "content_schema_counts_separate_current_lagging_and_unknown",
        check_content_schema_counts_separate_current_lagging_and_unknown,
    ),
    (
        "a_fresh_database_has_no_accounts_and_reports_its_schema_version",
        check_a_fresh_database_has_no_accounts_and_reports_its_schema_version,
    ),
    (
        "an_account_round_trips_and_is_found_by_username_and_id",
        check_an_account_round_trips_and_is_found_by_username_and_id,
    ),
    (
        "a_duplicate_username_is_refused",
        check_a_duplicate_username_is_refused,
    ),
    (
        "a_revocation_moves_the_session_epoch_once",
        check_a_revocation_moves_the_session_epoch_once,
    ),
    (
        "the_epoch_is_at_zero_on_a_fresh_control_plane",
        check_the_epoch_is_at_zero_on_a_fresh_control_plane,
    ),
    (
        "the_bucket_allows_the_burst_then_refuses_and_refills",
        check_the_bucket_allows_the_burst_then_refuses_and_refills,
    ),
    (
        "concurrent_bucket_charges_do_not_double_spend",
        check_concurrent_bucket_charges_do_not_double_spend,
    ),
    (
        "the_stream_cap_counts_nodes_and_a_killed_nodes_lease_expires",
        check_the_stream_cap_counts_nodes_and_a_killed_nodes_lease_expires,
    ),
    (
        "the_heartbeat_extends_this_nodes_leases_and_reaps_expired_rows",
        check_the_heartbeat_extends_this_nodes_leases_and_reaps_expired_rows,
    ),
    (
        "account_roots_and_disable_state_round_trip_and_filter_service_accounts",
        check_account_roots_and_disable_state_round_trip_and_filter_service_accounts,
    ),
    (
        "a_session_round_trips_by_token_hash_and_can_be_revoked",
        check_a_session_round_trips_by_token_hash_and_can_be_revoked,
    ),
    (
        "revoking_other_sessions_keeps_the_named_one",
        check_revoking_other_sessions_keeps_the_named_one,
    ),
    (
        "expired_sessions_are_removed",
        check_expired_sessions_are_removed,
    ),
    (
        "the_oldest_sessions_are_listed_first_for_the_session_cap",
        check_the_oldest_sessions_are_listed_first_for_the_session_cap,
    ),
    (
        "server_settings_round_trip",
        check_server_settings_round_trip,
    ),
    (
        "builtin_roles_are_seeded_with_explicit_permission_sets",
        check_builtin_roles_are_seeded_with_explicit_permission_sets,
    ),
    (
        "the_last_enabled_admin_cannot_be_demoted_or_disabled",
        check_the_last_enabled_admin_cannot_be_demoted_or_disabled,
    ),
    (
        "stale_role_updates_are_rejected_without_changing_the_role",
        check_stale_role_updates_are_rejected_without_changing_the_role,
    ),
    (
        "audited_admin_transitions_are_recorded_without_credentials",
        check_audited_admin_transitions_are_recorded_without_credentials,
    ),
    (
        "a_role_with_an_unknown_permission_name_is_refused",
        check_a_role_with_an_unknown_permission_name_is_refused,
    ),
    (
        "a_node_registers_heartbeats_and_is_listed",
        check_a_node_registers_heartbeats_and_is_listed,
    ),
    (
        "an_account_is_placed_on_a_node_and_read_back",
        check_an_account_is_placed_on_a_node_and_read_back,
    ),
    (
        "node_scoped_placement_pages_rotate_without_gaps_and_validate_inputs",
        check_node_scoped_placement_pages_rotate_without_gaps_and_validate_inputs,
    ),
    (
        "a_stale_generation_is_refused_and_leaves_the_placement_alone",
        check_a_stale_generation_is_refused_and_leaves_the_placement_alone,
    ),
    (
        "a_move_marks_the_placement_moving_and_an_abort_leaves_it_on_the_source",
        check_a_move_marks_the_placement_moving_and_an_abort_leaves_it_on_the_source,
    ),
    (
        "a_verified_move_is_recorded_with_its_instant",
        check_a_verified_move_is_recorded_with_its_instant,
    ),
    (
        "a_draining_node_accepts_no_new_account_and_an_unknown_node_is_refused",
        check_a_draining_node_accepts_no_new_account_and_an_unknown_node_is_refused,
    ),
    (
        "a_due_work_item_is_claimed_once_and_only_by_the_owning_node",
        check_a_due_work_item_is_claimed_once_and_only_by_the_owning_node,
    ),
    (
        "an_expired_work_lease_is_claimable_again",
        check_an_expired_work_lease_is_claimable_again,
    ),
    (
        "a_stale_owner_cannot_complete_a_work_item",
        check_a_stale_owner_cannot_complete_a_work_item,
    ),
    (
        "a_failed_work_item_is_retried_with_backoff_then_fails",
        check_a_failed_work_item_is_retried_with_backoff_then_fails,
    ),
    (
        "a_work_item_lease_renews_only_for_the_live_claim",
        check_a_work_item_lease_renews_only_for_the_live_claim,
    ),
    (
        "work_item_dispositions_are_fenced_by_the_claim_generation",
        check_work_item_dispositions_are_fenced_by_the_claim_generation,
    ),
    (
        "queue_depth_counts_expired_leases_as_due_work",
        check_queue_depth_counts_expired_leases_as_due_work,
    ),
    (
        "an_account_lease_is_exclusive_and_expires",
        check_an_account_lease_is_exclusive_and_expires,
    ),
    (
        "an_attachment_object_round_trips_and_is_removed",
        check_an_attachment_object_round_trips_and_is_removed,
    ),
    (
        "h026_keyset_pages_and_batched_queue_helpers_preserve_live_leases",
        check_h026_keyset_pages_and_batched_queue_helpers_preserve_live_leases,
    ),
    (
        "a_session_touch_is_monotonic_and_cannot_revive_a_dead_session",
        check_a_session_touch_is_monotonic_and_cannot_revive_a_dead_session,
    ),
    (
        "a_work_item_redirect_is_fenced_by_the_claim_generation",
        check_a_work_item_redirect_is_fenced_by_the_claim_generation,
    ),
];

pub(crate) async fn run_suite<F, Fut>(mut open: F)
where
    F: FnMut() -> Fut,
    Fut: Future<Output = ContractPlane>,
{
    for (name, check) in CHECKS {
        println!("running control contract check: {name}");
        let ContractPlane { store, close } = open().await;
        check(&store).await;
        drop(store);
        close.await;
    }
}

fn node(node_id: &str, generation: i64) -> Node {
    Node {
        node_id: node_id.to_owned(),
        endpoint: format!("http://127.0.0.1:8080/{node_id}"),
        node_role: "content".to_owned(),
        generation,
        capacity_runtimes: 32,
        capacity_streams: 16,
        open_runtimes: 0,
        active_streams: 0,
        state: "ready".to_owned(),
        heartbeat_at_ms: 0,
        release: "test".to_owned(),
    }
}

fn check_a_node_registers_heartbeats_and_is_listed(store: &ControlStore) -> CheckFuture<'_> {
    Box::pin(async move {
        let now = now_ms();
        store.register_node(&node("node-a", 1)).await.unwrap();

        let read = store.node_by_id("node-a").await.unwrap().unwrap();
        assert_eq!(read.generation, 1);
        assert_eq!(read.state, "ready");
        assert_eq!(read.node_role, "content");

        assert!(store.heartbeat_node("node-a", now, 3, 7).await.unwrap());
        let read = store.node_by_id("node-a").await.unwrap().unwrap();
        assert_eq!(read.heartbeat_at_ms, now);
        assert_eq!(read.open_runtimes, 3);
        assert_eq!(read.active_streams, 7);
        // The capacity the node registered is its limit, not its usage, so
        // the router can tell a full node from a busy one.
        assert_eq!(read.capacity_runtimes, 32);
        assert_eq!(read.capacity_streams, 16);

        // An unknown node is not heartbeated, so it learns to register again.
        assert!(!store.heartbeat_node("node-z", now, 0, 0).await.unwrap());

        store.register_node(&node("node-b", 1)).await.unwrap();
        let all = store.list_nodes().await.unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].node_id, "node-a");
        assert_eq!(all[1].node_id, "node-b");

        assert!(
            store
                .set_node_state("node-b", "draining", now)
                .await
                .unwrap()
        );
        assert_eq!(
            store.node_by_id("node-b").await.unwrap().unwrap().state,
            "draining"
        );
        assert!(
            store
                .set_node_state("node-b", "not-a-state", now)
                .await
                .is_err()
        );
    })
}

fn check_an_account_is_placed_on_a_node_and_read_back(store: &ControlStore) -> CheckFuture<'_> {
    Box::pin(async move {
        let now = now_ms();
        store
            .insert_account(&account("alpha", "hash"))
            .await
            .unwrap();
        store
            .insert_account(&account("beta", "hash"))
            .await
            .unwrap();
        store.register_node(&node("node-a", 1)).await.unwrap();
        store.register_node(&node("node-b", 1)).await.unwrap();

        let placement = store
            .place_account("id-alpha", "node-a", None, now)
            .await
            .unwrap();
        assert_eq!(placement.generation, 1);
        assert_eq!(placement.state, "ready");
        assert_eq!(placement.node_id, "node-a");

        store
            .place_account("id-beta", "node-b", None, now)
            .await
            .unwrap();

        let read = store.placement_for("id-alpha").await.unwrap().unwrap();
        assert_eq!(read.node_id, "node-a");
        assert_eq!(read.generation, 1);

        let all = store.list_placements().await.unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].account_id, "id-alpha");
        assert_eq!(all[1].account_id, "id-beta");

        let on_a = store.placements_by_node("node-a").await.unwrap();
        assert_eq!(on_a.len(), 1);
        assert_eq!(on_a[0].account_id, "id-alpha");
        let on_b = store.placements_by_node("node-b").await.unwrap();
        assert_eq!(on_b.len(), 1);
        assert_eq!(on_b[0].account_id, "id-beta");
    })
}

fn check_node_scoped_placement_pages_rotate_without_gaps_and_validate_inputs(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        let now = now_ms();
        for name in ["alpha", "bravo", "charlie", "delta", "echo", "foxtrot"] {
            store.insert_account(&account(name, "hash")).await.unwrap();
        }
        store.register_node(&node("node-a", 1)).await.unwrap();
        store.register_node(&node("node-b", 1)).await.unwrap();
        for (account_id, node_id) in [
            ("id-alpha", "node-a"),
            ("id-bravo", "node-b"),
            ("id-charlie", "node-a"),
            ("id-delta", "node-b"),
            ("id-echo", "node-a"),
            ("id-foxtrot", "node-a"),
        ] {
            store
                .place_account(account_id, node_id, None, now)
                .await
                .unwrap();
        }
        assert!(
            store
                .begin_move("id-foxtrot", "node-a", "node-b", now)
                .await
                .unwrap()
        );

        let first = store
            .list_placements_page_for_node("node-a", 2, None)
            .await
            .unwrap();
        let repeat_first = store
            .list_placements_page_for_node("node-a", 2, None)
            .await
            .unwrap();
        assert_eq!(
            first.next_cursor, repeat_first.next_cursor,
            "the first page cursor is deterministic"
        );
        assert_eq!(
            first
                .items
                .iter()
                .map(|placement| placement.account_id.as_str())
                .collect::<Vec<_>>(),
            vec!["id-alpha", "id-charlie"]
        );
        assert!(first.next_cursor.is_some());

        let mut cursor = None;
        let mut observed = Vec::new();
        loop {
            let page = store
                .list_placements_page_for_node("node-a", 2, cursor.as_deref())
                .await
                .unwrap();
            observed.extend(page.items.into_iter().map(|placement| placement.account_id));
            cursor = page.next_cursor;
            if cursor.is_none() {
                break;
            }
        }
        assert_eq!(observed, vec!["id-alpha", "id-charlie", "id-echo"]);
        let unique: std::collections::HashSet<_> = observed.iter().collect();
        assert_eq!(
            unique.len(),
            observed.len(),
            "a rotation contains no duplicates"
        );
        let wrapped = store
            .list_placements_page_for_node("node-a", 2, None)
            .await
            .unwrap();
        assert_eq!(wrapped.items[0].account_id, observed[0]);

        let empty = store
            .list_placements_page_for_node("node-empty", 2, None)
            .await
            .unwrap();
        assert!(empty.items.is_empty());
        assert!(empty.next_cursor.is_none());
        assert_eq!(
            store
                .list_placements_page_for_node("node-a", 0, None)
                .await
                .unwrap_err()
                .to_string(),
            "invalid_limit"
        );
        assert_eq!(
            store
                .list_placements_page_for_node("node-a", 1001, None)
                .await
                .unwrap_err()
                .to_string(),
            "invalid_limit"
        );
        assert_eq!(
            store
                .list_placements_page_for_node("node-a", 2, Some("bad-cursor"))
                .await
                .unwrap_err()
                .to_string(),
            "invalid_cursor"
        );
    })
}

fn check_a_stale_generation_is_refused_and_leaves_the_placement_alone(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        let now = now_ms();
        store
            .insert_account(&account("alpha", "hash"))
            .await
            .unwrap();
        store.register_node(&node("node-a", 1)).await.unwrap();
        store.register_node(&node("node-b", 1)).await.unwrap();
        store.register_node(&node("node-c", 1)).await.unwrap();
        store.register_node(&node("node-d", 1)).await.unwrap();
        store
            .place_account("id-alpha", "node-a", None, now)
            .await
            .unwrap();

        // The first move observes generation 1 and succeeds.
        let moved = store
            .place_account("id-alpha", "node-b", Some(1), now)
            .await
            .unwrap();
        assert_eq!(moved.generation, 2);
        assert_eq!(moved.node_id, "node-b");

        // A retry that still carries generation 1 is stale and refused, so no
        // sequence of retries can place the account on a third node.
        let refused = store
            .place_account("id-alpha", "node-c", Some(1), now)
            .await;
        assert!(refused.is_err(), "a stale generation must be refused");
        assert!(
            refused
                .unwrap_err()
                .0
                .contains("placement_generation_stale")
        );

        // A caller with no observation may not move an account that already
        // has a placement.
        let unobserved = store.place_account("id-alpha", "node-d", None, now).await;
        assert!(unobserved.is_err());

        let read = store.placement_for("id-alpha").await.unwrap().unwrap();
        assert_eq!(read.node_id, "node-b");
        assert_eq!(read.generation, 2);
    })
}

fn check_a_move_marks_the_placement_moving_and_an_abort_leaves_it_on_the_source(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        let now = now_ms();
        store
            .insert_account(&account("alpha", "hash"))
            .await
            .unwrap();
        store.register_node(&node("node-a", 1)).await.unwrap();
        store.register_node(&node("node-b", 1)).await.unwrap();
        store
            .place_account("id-alpha", "node-a", None, now)
            .await
            .unwrap();

        assert!(
            store
                .begin_move("id-alpha", "node-a", "node-b", now)
                .await
                .unwrap()
        );
        let read = store.placement_for("id-alpha").await.unwrap().unwrap();
        assert_eq!(read.state, "moving");
        assert_eq!(read.node_id, "node-a");

        let entry = store.move_for("id-alpha").await.unwrap().unwrap();
        assert_eq!(entry.state, "moving");
        assert_eq!(entry.from_node.as_deref(), Some("node-a"));
        assert_eq!(entry.to_node.as_deref(), Some("node-b"));

        // An aborted move leaves the account on its source node.
        assert!(store.abort_move("id-alpha").await.unwrap());
        let read = store.placement_for("id-alpha").await.unwrap().unwrap();
        assert_eq!(read.state, "ready");
        assert_eq!(read.node_id, "node-a");
        assert_eq!(
            store.move_for("id-alpha").await.unwrap().unwrap().state,
            "aborted"
        );
    })
}

fn check_a_draining_node_accepts_no_new_account_and_an_unknown_node_is_refused(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        let now = now_ms();
        store
            .insert_account(&account("alpha", "hash"))
            .await
            .unwrap();
        store
            .insert_account(&account("beta", "hash"))
            .await
            .unwrap();
        store.register_node(&node("node-a", 1)).await.unwrap();
        store.register_node(&node("node-b", 1)).await.unwrap();
        store
            .place_account("id-alpha", "node-a", None, now)
            .await
            .unwrap();

        // An unregistered node cannot be given an account at all.
        let unknown = store.place_account("id-beta", "node-z", None, now).await;
        assert!(unknown.is_err());
        assert!(unknown.unwrap_err().0.contains("placement_node_unknown"));

        // A draining node keeps the accounts it owns but accepts no new one.
        assert!(
            store
                .set_node_state("node-a", "draining", now)
                .await
                .unwrap()
        );
        let refused = store.place_account("id-beta", "node-a", None, now).await;
        assert!(refused.is_err());
        assert!(refused.unwrap_err().0.contains("placement_node_not_ready"));

        // The account the draining node already owns stays there.
        let kept = store
            .place_account("id-alpha", "node-a", Some(1), now)
            .await
            .unwrap();
        assert_eq!(kept.node_id, "node-a");

        // A ready node still takes an account.
        let accepted = store
            .place_account("id-beta", "node-b", None, now)
            .await
            .unwrap();
        assert_eq!(accepted.node_id, "node-b");
    })
}

fn check_a_verified_move_is_recorded_with_its_instant(store: &ControlStore) -> CheckFuture<'_> {
    Box::pin(async move {
        let now = now_ms();
        store
            .insert_account(&account("alpha", "hash"))
            .await
            .unwrap();
        store.register_node(&node("node-a", 1)).await.unwrap();
        store.register_node(&node("node-b", 1)).await.unwrap();
        store
            .place_account("id-alpha", "node-a", None, now)
            .await
            .unwrap();
        store
            .begin_move("id-alpha", "node-a", "node-b", now)
            .await
            .unwrap();
        assert!(store.complete_move("id-alpha", now + 5).await.unwrap());

        let entry = store.move_for("id-alpha").await.unwrap().unwrap();
        assert_eq!(entry.state, "verified");
        assert_eq!(entry.verified_at_ms, Some(now + 5));
        assert_eq!(
            store
                .placement_for("id-alpha")
                .await
                .unwrap()
                .unwrap()
                .state,
            "ready"
        );

        // A move that is already verified cannot be completed twice.
        assert!(!store.complete_move("id-alpha", now + 6).await.unwrap());

        let moves = store.list_moves().await.unwrap();
        assert_eq!(moves.len(), 1);
        assert_eq!(moves[0].account_id, "id-alpha");
    })
}

fn work_item(id: &str, node_id: &str, due_at_ms: i64) -> WorkItem {
    WorkItem {
        id: id.to_owned(),
        kind: "task".to_owned(),
        account_id: "account-1".to_owned(),
        node_id: node_id.to_owned(),
        due_at_ms,
        state: WorkItemState::Queued,
        attempts: 0,
        lease_owner: None,
        lease_until_ms: None,
        payload_json: None,
        last_error: None,
        updated_at_ms: 0,
    }
}

fn check_a_due_work_item_is_claimed_once_and_only_by_the_owning_node(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        let now = now_ms();
        store
            .enqueue_work_item(&work_item("work-1", "n1", now))
            .await
            .unwrap();
        assert!(
            store
                .claim_work_items("n2", "owner-2", &[], 1, now, 1_000)
                .await
                .unwrap()
                .is_empty()
        );
        let claimed = store
            .claim_work_items("n1", "owner-1", &[], 1, now, 1_000)
            .await
            .unwrap();
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].id, "work-1");
        assert_eq!(claimed[0].attempts, 1);
        assert!(
            store
                .claim_work_items("n1", "owner-2", &[], 1, now, 1_000)
                .await
                .unwrap()
                .is_empty()
        );
    })
}

fn check_an_expired_work_lease_is_claimable_again(store: &ControlStore) -> CheckFuture<'_> {
    Box::pin(async move {
        let now = now_ms();
        store
            .enqueue_work_item(&work_item("work-1", "n1", now))
            .await
            .unwrap();
        let first = store
            .claim_work_items("n1", "owner-1", &[], 1, now, 100)
            .await
            .unwrap();
        assert_eq!(first.len(), 1);
        let second = store
            .claim_work_items("n1", "owner-2", &[], 1, now + 101, 100)
            .await
            .unwrap();
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].id, "work-1");
        assert_eq!(second[0].attempts, 2);
    })
}

fn check_a_stale_owner_cannot_complete_a_work_item(store: &ControlStore) -> CheckFuture<'_> {
    Box::pin(async move {
        let now = now_ms();
        store
            .enqueue_work_item(&work_item("work-1", "n1", now))
            .await
            .unwrap();
        let claimed = store
            .claim_work_items("n1", "owner-a", &[], 1, now, 1_000)
            .await
            .unwrap();
        assert_eq!(claimed.len(), 1);
        assert!(
            !store
                .complete_work_item("work-1", "owner-b", claimed[0].attempts, now)
                .await
                .unwrap()
        );
        let leased = store
            .list_work_items(&WorkItemFilter {
                state: Some(WorkItemState::Leased),
                ..WorkItemFilter::default()
            })
            .await
            .unwrap();
        assert_eq!(leased.len(), 1);
        assert_eq!(leased[0].lease_owner.as_deref(), Some("owner-a"));
    })
}

fn check_a_failed_work_item_is_retried_with_backoff_then_fails(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        let now = now_ms();
        store
            .enqueue_work_item(&work_item("work-1", "n1", now))
            .await
            .unwrap();
        let mut claim_at_ms = now;
        for attempt in 1..=5 {
            let claimed = store
                .claim_work_items("n1", "worker", &[], 1, claim_at_ms, 1_000)
                .await
                .unwrap();
            assert_eq!(claimed.len(), 1);
            assert_eq!(claimed[0].attempts, attempt);
            assert!(
                store
                    .fail_work_item("work-1", "worker", claimed[0].attempts, "failure", now)
                    .await
                    .unwrap()
            );
            let item = store
                .list_work_items(&WorkItemFilter::default())
                .await
                .unwrap()
                .into_iter()
                .next()
                .unwrap();
            if attempt < 5 {
                assert_eq!(item.state, WorkItemState::Queued);
                if attempt == 1 {
                    assert_eq!(item.due_at_ms, now + 1_000);
                } else if attempt == 2 {
                    assert_eq!(item.due_at_ms, now + 2_000);
                }
                claim_at_ms = item.due_at_ms;
            } else {
                assert_eq!(item.state, WorkItemState::Failed);
            }
        }
    })
}

async fn single_work_item(store: &ControlStore) -> WorkItem {
    store
        .list_work_items(&WorkItemFilter::default())
        .await
        .unwrap()
        .into_iter()
        .next()
        .expect("one work item exists")
}

fn check_a_work_item_lease_renews_only_for_the_live_claim(store: &ControlStore) -> CheckFuture<'_> {
    Box::pin(async move {
        let now = now_ms();
        store
            .enqueue_work_item(&work_item("work-1", "n1", now))
            .await
            .unwrap();
        let claimed = store
            .claim_work_items("n1", "owner-a", &[], 1, now, 1_000)
            .await
            .unwrap();
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].attempts, 1);
        assert_eq!(claimed[0].lease_until_ms, Some(now + 1_000));
        let initial = claimed[0].clone();

        // A wrong owner or stale attempt writes nothing.
        assert!(
            !store
                .renew_work_item_lease("work-1", "owner-b", 1, now + 100, 1_000)
                .await
                .unwrap()
        );
        assert_eq!(single_work_item(store).await, initial);
        assert!(
            !store
                .renew_work_item_lease("work-1", "owner-a", 2, now + 100, 1_000)
                .await
                .unwrap()
        );
        assert_eq!(single_work_item(store).await, initial);

        // The matching live claim is extended.
        assert!(
            store
                .renew_work_item_lease("work-1", "owner-a", 1, now + 400, 1_000)
                .await
                .unwrap()
        );
        let renewed = single_work_item(store).await;
        assert_eq!(renewed.lease_until_ms, Some(now + 1_400));
        assert_eq!(renewed.updated_at_ms, now + 400);
        assert_eq!(renewed.state, WorkItemState::Leased);
        assert_eq!(renewed.attempts, 1);
        assert_eq!(renewed.lease_owner.as_deref(), Some("owner-a"));

        // The valid claim completes exactly once.
        assert!(
            store
                .complete_work_item("work-1", "owner-a", 1, now + 500)
                .await
                .unwrap()
        );
        assert!(
            !store
                .complete_work_item("work-1", "owner-a", 1, now + 501)
                .await
                .unwrap()
        );
        let done = single_work_item(store).await;
        assert_eq!(done.state, WorkItemState::Done);
        assert_eq!(done.attempts, 1);
        assert_eq!(done.lease_owner, None);
        assert_eq!(done.lease_until_ms, None);

        // An expired lease cannot be renewed even by its matching claim.
        store
            .enqueue_work_item(&work_item("work-2", "n1", now))
            .await
            .unwrap();
        let claimed = store
            .claim_work_items("n1", "owner-a", &[], 1, now, 100)
            .await
            .unwrap();
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].id, "work-2");
        let expired = claimed[0].clone();
        assert!(
            !store
                .renew_work_item_lease("work-2", "owner-a", 1, now + 100, 100)
                .await
                .unwrap()
        );
        let after = store
            .list_work_items(&WorkItemFilter {
                state: Some(WorkItemState::Leased),
                ..WorkItemFilter::default()
            })
            .await
            .unwrap();
        assert_eq!(after, vec![expired]);
    })
}

fn check_work_item_dispositions_are_fenced_by_the_claim_generation(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        let now = now_ms();
        store
            .enqueue_work_item(&work_item("work-1", "n1", now))
            .await
            .unwrap();
        let first = store
            .claim_work_items("n1", "owner-a", &[], 1, now, 100)
            .await
            .unwrap();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].attempts, 1);

        // Re-claim as the same owner after expiry: only attempts distinguishes
        // the two generations.
        let newer = store
            .claim_work_items("n1", "owner-a", &[], 1, now + 101, 5_000)
            .await
            .unwrap();
        assert_eq!(newer.len(), 1);
        assert_eq!(newer[0].attempts, 2);
        assert_eq!(newer[0].lease_owner.as_deref(), Some("owner-a"));
        assert_eq!(newer[0].lease_until_ms, Some(now + 5_101));
        let expected = newer[0].clone();

        // A stale generation cannot complete, reschedule, fail or re-arm.
        assert!(
            !store
                .complete_work_item("work-1", "owner-a", 1, now + 102)
                .await
                .unwrap()
        );
        assert_eq!(single_work_item(store).await, expected);
        assert!(
            !store
                .reschedule_work_item("work-1", "owner-a", 1, now + 9_000, now + 102)
                .await
                .unwrap()
        );
        assert_eq!(single_work_item(store).await, expected);
        assert!(
            !store
                .fail_work_item("work-1", "owner-a", 1, "stale failure", now + 102)
                .await
                .unwrap()
        );
        assert_eq!(single_work_item(store).await, expected);
        assert!(
            !store
                .rearm_work_item(
                    "work-1",
                    "owner-a",
                    1,
                    now + 9_000,
                    "stale rearm",
                    now + 102
                )
                .await
                .unwrap()
        );
        assert_eq!(single_work_item(store).await, expected);

        // A wrong owner with the current generation also writes nothing.
        assert!(
            !store
                .complete_work_item("work-1", "owner-b", 2, now + 102)
                .await
                .unwrap()
        );
        assert!(
            !store
                .reschedule_work_item("work-1", "owner-b", 2, now + 9_000, now + 102)
                .await
                .unwrap()
        );
        assert!(
            !store
                .fail_work_item("work-1", "owner-b", 2, "wrong owner", now + 102)
                .await
                .unwrap()
        );
        assert!(
            !store
                .rearm_work_item(
                    "work-1",
                    "owner-b",
                    2,
                    now + 9_000,
                    "wrong owner",
                    now + 102
                )
                .await
                .unwrap()
        );
        assert_eq!(single_work_item(store).await, expected);

        // The current claim can re-arm once, resetting attempts and keeping
        // the failure reason.
        assert!(
            store
                .rearm_work_item(
                    "work-1",
                    "owner-a",
                    2,
                    now + 7_000,
                    "real failure",
                    now + 103
                )
                .await
                .unwrap()
        );
        assert!(
            !store
                .rearm_work_item("work-1", "owner-a", 2, now + 7_000, "duplicate", now + 104)
                .await
                .unwrap()
        );
        let rearmed = single_work_item(store).await;
        assert_eq!(rearmed.state, WorkItemState::Queued);
        assert_eq!(rearmed.due_at_ms, now + 7_000);
        assert_eq!(rearmed.attempts, 0);
        assert_eq!(rearmed.lease_owner, None);
        assert_eq!(rearmed.lease_until_ms, None);
        assert_eq!(rearmed.last_error.as_deref(), Some("real failure"));
    })
}

fn check_queue_depth_counts_expired_leases_as_due_work(store: &ControlStore) -> CheckFuture<'_> {
    Box::pin(async move {
        let now = 1_000;
        store
            .enqueue_work_item(&work_item("queued", "n1", 2_000))
            .await
            .unwrap();
        let mut expired = work_item("expired", "n1", 500);
        expired.state = WorkItemState::Leased;
        expired.attempts = 1;
        expired.lease_owner = Some("worker-a".into());
        expired.lease_until_ms = Some(900);
        store.enqueue_work_item(&expired).await.unwrap();
        let mut live = work_item("live", "n1", 100);
        live.state = WorkItemState::Leased;
        live.attempts = 1;
        live.lease_owner = Some("worker-a".into());
        live.lease_until_ms = Some(5_000);
        store.enqueue_work_item(&live).await.unwrap();
        let mut failed = work_item("failed", "n1", 50);
        failed.state = WorkItemState::Failed;
        store.enqueue_work_item(&failed).await.unwrap();

        let depths = store.queue_depth(now).await.unwrap();
        assert_eq!(depths.len(), 1);
        assert_eq!(depths[0].kind, "task");
        assert_eq!(depths[0].queued, 1);
        assert_eq!(depths[0].leased, 2);
        assert_eq!(depths[0].failed, 1);
        assert_eq!(depths[0].oldest_due_at_ms, Some(500));

        // At the exact expiry instant the lease is due; before it, it is not.
        let depths = store.queue_depth(899).await.unwrap();
        assert_eq!(depths[0].oldest_due_at_ms, Some(2_000));
        let depths = store.queue_depth(4_999).await.unwrap();
        assert_eq!(depths[0].oldest_due_at_ms, Some(500));
        let depths = store.queue_depth(5_000).await.unwrap();
        assert_eq!(depths[0].oldest_due_at_ms, Some(100));
    })
}

fn check_an_account_lease_is_exclusive_and_expires(store: &ControlStore) -> CheckFuture<'_> {
    Box::pin(async move {
        let now = now_ms();
        assert!(
            store
                .acquire_account_lease("account-1", "owner-a", now, 100)
                .await
                .unwrap()
        );
        assert!(
            !store
                .acquire_account_lease("account-1", "owner-b", now + 50, 100)
                .await
                .unwrap()
        );
        assert!(
            store
                .acquire_account_lease("account-1", "owner-b", now + 100, 100)
                .await
                .unwrap()
        );
        assert!(
            !store
                .release_account_lease("account-1", "owner-a")
                .await
                .unwrap()
        );
        let lease = store.account_lease("account-1").await.unwrap().unwrap();
        assert_eq!(lease.owner, "owner-b");
        assert_eq!(lease.until_ms, now + 200);
    })
}

fn check_an_attachment_object_round_trips_and_is_removed(store: &ControlStore) -> CheckFuture<'_> {
    Box::pin(async move {
        let object = AttachmentObject {
            account_id: "account-1".to_owned(),
            sha256: "abc123".to_owned(),
            bytes: 123,
            backend: "local".to_owned(),
            created_at_ms: 42,
        };
        store.record_attachment_object(&object).await.unwrap();
        assert_eq!(
            store
                .attachment_object("account-1", "abc123")
                .await
                .unwrap(),
            Some(object.clone())
        );
        assert_eq!(
            store.list_attachment_objects("account-1").await.unwrap(),
            vec![object]
        );
        assert_eq!(store.attachment_object_count("account-1").await.unwrap(), 1);
        assert_eq!(
            store.attachment_object_bytes("account-1").await.unwrap(),
            123
        );
        assert_eq!(
            store.attachment_backend_counts().await.unwrap(),
            vec![("local".to_owned(), 1)]
        );
        assert!(
            store
                .delete_attachment_object("account-1", "abc123")
                .await
                .unwrap()
        );
        assert_eq!(
            store
                .attachment_object("account-1", "abc123")
                .await
                .unwrap(),
            None
        );
        assert_eq!(store.attachment_object_count("account-1").await.unwrap(), 0);
        assert_eq!(store.attachment_object_bytes("account-1").await.unwrap(), 0);
    })
}

fn check_a_session_touch_is_monotonic_and_cannot_revive_a_dead_session(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        let hash = password::hash_password("admin").unwrap();
        store
            .insert_account(&account("admin", &hash))
            .await
            .unwrap();
        store
            .insert_session(&Session {
                id: "session-touch".into(),
                account_id: "id-admin".into(),
                token_hash: "hash-touch".into(),
                created_at_ms: 1_000,
                last_seen_at_ms: 1_000,
                expires_at_ms: 10_000,
                revoked_at_ms: None,
                user_agent: None,
                source_addr: None,
            })
            .await
            .unwrap();

        // A live touch advances last-seen and never shortens the expiry.
        store
            .touch_session("session-touch", 5_000, 10_000)
            .await
            .unwrap();
        let read = store
            .session_by_token_hash("hash-touch")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(read.last_seen_at_ms, 5_000);
        assert_eq!(read.expires_at_ms, 10_000);

        // A delayed, out-of-order touch cannot rewind either timestamp.
        store
            .touch_session("session-touch", 2_000, 9_000)
            .await
            .unwrap();
        let read = store
            .session_by_token_hash("hash-touch")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(read.last_seen_at_ms, 5_000);
        assert_eq!(read.expires_at_ms, 10_000);

        // A later touch extends the expiry.
        store
            .touch_session("session-touch", 6_000, 20_000)
            .await
            .unwrap();
        let read = store
            .session_by_token_hash("hash-touch")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(read.last_seen_at_ms, 6_000);
        assert_eq!(read.expires_at_ms, 20_000);

        // A touch enqueued at or after the stored expiry cannot revive it.
        store
            .touch_session("session-touch", 20_000, 40_000)
            .await
            .unwrap();
        store
            .touch_session("session-touch", 25_000, 40_000)
            .await
            .unwrap();
        let read = store
            .session_by_token_hash("hash-touch")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(read.last_seen_at_ms, 6_000);
        assert_eq!(read.expires_at_ms, 20_000);

        // A revoked session is never touched, even by a later enqueue.
        store.revoke_session("session-touch", 7_000).await.unwrap();
        store
            .touch_session("session-touch", 8_000, 50_000)
            .await
            .unwrap();
        let read = store
            .session_by_token_hash("hash-touch")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(read.revoked_at_ms, Some(7_000));
        assert_eq!(read.last_seen_at_ms, 6_000);
        assert_eq!(read.expires_at_ms, 20_000);
    })
}

fn check_a_work_item_redirect_is_fenced_by_the_claim_generation(
    store: &ControlStore,
) -> CheckFuture<'_> {
    Box::pin(async move {
        let now = now_ms();
        store
            .enqueue_work_item(&work_item("work-1", "n1", now))
            .await
            .unwrap();
        let claimed = store
            .claim_work_items("n1", "owner-a", &[], 1, now, 1_000)
            .await
            .unwrap();
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].attempts, 1);
        let claimed_row = claimed[0].clone();

        // A stale lease owner and a stale attempt both write nothing.
        assert!(
            !store
                .redirect_work_item("work-1", "owner-b", 1, "n2", now + 10)
                .await
                .unwrap()
        );
        assert_eq!(single_work_item(store).await, claimed_row);
        assert!(
            !store
                .redirect_work_item("work-1", "owner-a", 2, "n2", now + 10)
                .await
                .unwrap()
        );
        assert_eq!(single_work_item(store).await, claimed_row);

        // The live claim moves the item back to the queue on its owning node.
        assert!(
            store
                .redirect_work_item("work-1", "owner-a", 1, "n2", now + 20)
                .await
                .unwrap()
        );
        let redirected = single_work_item(store).await;
        assert_eq!(redirected.node_id, "n2");
        assert_eq!(redirected.state, WorkItemState::Queued);
        assert_eq!(redirected.attempts, 0);
        assert_eq!(redirected.lease_owner, None);
        assert_eq!(redirected.lease_until_ms, None);
        assert_eq!(redirected.last_error, None);
        assert_eq!(redirected.updated_at_ms, now + 20);

        // The old node can no longer claim it; the owning node can.
        assert!(
            store
                .claim_work_items("n1", "owner-b", &[], 1, now + 20, 1_000)
                .await
                .unwrap()
                .is_empty()
        );
        let reclaimed = store
            .claim_work_items("n2", "owner-b", &[], 1, now + 20, 100)
            .await
            .unwrap();
        assert_eq!(reclaimed.len(), 1);
        assert_eq!(reclaimed[0].id, "work-1");
        assert_eq!(reclaimed[0].attempts, 1);

        // After a reclaim increments attempts, the previous generation's
        // redirect cannot overwrite the live row.
        let live = store
            .claim_work_items("n2", "owner-b", &[], 1, now + 121, 5_000)
            .await
            .unwrap();
        assert_eq!(live.len(), 1);
        assert_eq!(live[0].attempts, 2);
        let live_row = live[0].clone();
        assert!(
            !store
                .redirect_work_item("work-1", "owner-b", 1, "n1", now + 122)
                .await
                .unwrap()
        );
        assert_eq!(single_work_item(store).await, live_row);
        assert!(
            store
                .redirect_work_item("work-1", "owner-b", 2, "n3", now + 123)
                .await
                .unwrap()
        );
        let moved = single_work_item(store).await;
        assert_eq!(moved.node_id, "n3");
        assert_eq!(moved.state, WorkItemState::Queued);
        assert_eq!(moved.attempts, 1);

        // A queued row is not redirectable until it is claimed again.
        assert!(
            !store
                .redirect_work_item("work-1", "owner-b", 2, "n1", now + 124)
                .await
                .unwrap()
        );
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn sqlite_node_scoped_page_uses_the_existing_node_state_index() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("query-plan.sqlite3");
        let _store = ControlStore::open(&path).await.unwrap();
        let connection = rusqlite::Connection::open(&path).unwrap();
        let mut statement = connection
            .prepare(
                "EXPLAIN QUERY PLAN SELECT account_id,node_id,generation,state,updated_at_ms FROM account_placement WHERE node_id=?1 AND state='ready' AND account_id>?2 ORDER BY account_id LIMIT ?3",
            )
            .unwrap();
        let plan = statement
            .query_map(rusqlite::params!["node-a", "id-000", 257_i64], |row| {
                row.get::<_, String>(3)
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
            .join(" | ");
        assert!(
            plan.contains("account_placement_node"),
            "node-scoped page should use the existing index: {plan}"
        );
        assert!(
            plan.contains("ORDER BY") || plan.contains("TEMP B-TREE"),
            "record whether SQLite must order the node's eligible rows: {plan}"
        );
        println!("SQLite node-scoped placement EXPLAIN QUERY PLAN: {plan}");
    }

    #[tokio::test]
    async fn sqlite_runs_shared_control_contract() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().to_owned();
        let mut index = 0usize;
        run_suite(|| {
            let path = root.join(format!("contract-{index}.sqlite3"));
            index += 1;
            async move {
                let store = ControlStore::open(&path).await.unwrap();
                ContractPlane::new(store, async move {
                    std::fs::remove_file(path).unwrap();
                })
            }
        })
        .await;
    }
}
