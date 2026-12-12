//! H009: the due-work index, exercised through the public control API.
//!
//! The server's loops map one claimed row to one runtime open, so these are the
//! acceptance measurements: one due row among two hundred accounts, a lease that
//! keeps a second owner off the row, and a release that makes it due again.

use eggui_control::{Account, ControlStore, SCHEDULE_KINDS};

async fn store() -> (ControlStore, tempfile::TempDir) {
    let directory = tempfile::tempdir().unwrap();
    let store = ControlStore::open(directory.path().join("control.sqlite3"))
        .await
        .unwrap();
    (store, directory)
}

fn account(username: &str) -> Account {
    let now = eggui_control::now_ms();
    Account {
        id: format!("id-{username}"),
        username: username.to_owned(),
        display_name: username.to_owned(),
        password_hash: "hash".into(),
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

#[tokio::test]
async fn a_seeded_account_is_due_for_every_kind_and_missing_for_none() {
    let (store, _directory) = store().await;
    let now = eggui_control::now_ms();
    store.insert_account(&account("solo")).await.unwrap();
    for kind in SCHEDULE_KINDS {
        assert!(
            store
                .accounts_without_schedule(kind)
                .await
                .unwrap()
                .is_empty(),
            "{kind} should be seeded by account creation"
        );
    }
    let due = store
        .claim_due_schedules(
            vec!["tasks".into()],
            "owner-a".into(),
            now,
            now + 60_000,
            32,
        )
        .await
        .unwrap();
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].account_id, "id-solo");
}

#[tokio::test]
async fn content_schema_inventory_round_trips_through_the_control_plane() {
    let (store, _directory) = store().await;
    let now = eggui_control::now_ms();
    store.insert_account(&account("solo")).await.unwrap();
    // A fresh account has not been checked, so it counts as unknown.
    assert_eq!(
        store.content_schema_counts(71).await.unwrap(),
        eggui_control::ContentSchemaCounts {
            current: 0,
            lagging: 0,
            unknown: 1,
        }
    );
    assert_eq!(store.content_schema_of("id-solo").await.unwrap(), None);
    store
        .record_content_schema("id-solo", 70, now)
        .await
        .unwrap();
    assert_eq!(store.content_schema_of("id-solo").await.unwrap(), Some(70));
    assert_eq!(
        store.lagging_content_accounts(71).await.unwrap(),
        vec![lagging_account("solo", 70)],
        "a checked account behind this binary is reported by name"
    );
    store
        .record_content_schema("id-solo", 71, now)
        .await
        .unwrap();
    assert_eq!(
        store.content_schema_counts(71).await.unwrap(),
        eggui_control::ContentSchemaCounts {
            current: 1,
            lagging: 0,
            unknown: 0,
        }
    );
    assert!(store.lagging_content_accounts(71).await.unwrap().is_empty());
}

#[tokio::test]
async fn an_account_created_through_the_audited_route_is_due_for_every_kind() {
    let (store, _directory) = store().await;
    let admin = account("admin");
    store.insert_account(&admin).await.unwrap();
    // The admin route creates accounts through the audited insert, so this is
    // the path a new hosted account takes.
    let worker = account("worker");
    store
        .insert_account_audited(&worker, Some(&admin.id), Some("192.0.2.4"))
        .await
        .unwrap();
    for kind in SCHEDULE_KINDS {
        assert!(
            store
                .accounts_without_schedule(kind)
                .await
                .unwrap()
                .is_empty(),
            "{kind} should be seeded by the audited create"
        );
    }
    let now = eggui_control::now_ms();
    let due = store
        .claim_due_schedules(
            vec!["tasks".into()],
            "owner-a".into(),
            now,
            now + 60_000,
            32,
        )
        .await
        .unwrap();
    assert!(
        due.iter().any(|row| row.account_id == "id-worker"),
        "a newly created account is seen by the next tick"
    );
}

fn lagging_account(username: &str, version: i64) -> eggui_control::LaggingContentAccount {
    eggui_control::LaggingContentAccount {
        id: format!("id-{username}"),
        username: username.to_owned(),
        content_schema_version: version,
    }
}

#[tokio::test]
async fn one_due_row_among_two_hundred_accounts_is_the_only_one_claimed() {
    let (store, _directory) = store().await;
    let now = eggui_control::now_ms();
    for index in 0..200u32 {
        store
            .insert_account(&account(&format!("bulk{index:03}")))
            .await
            .unwrap();
    }
    // Account creation seeds every kind at now, so park all but one far ahead.
    let far = now + 3_600_000;
    for index in 1..200u32 {
        store
            .upsert_schedule(&format!("id-bulk{index:03}"), "tasks", far, now)
            .await
            .unwrap();
    }
    // The number the closure record quotes: one indexed query over 200 accounts,
    // most of them parked, returns exactly the due row.
    let started = std::time::Instant::now();
    let due = store
        .claim_due_schedules(
            vec!["tasks".into()],
            "owner-a".into(),
            now,
            now + 60_000,
            32,
        )
        .await
        .unwrap();
    let elapsed = started.elapsed();
    eprintln!(
        "due query over 200 accounts: {} row(s) in {:.3} ms",
        due.len(),
        elapsed.as_secs_f64() * 1000.0
    );
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].account_id, "id-bulk000");

    // A second owner, loop or process sees nothing while the lease stands.
    let again = store
        .claim_due_schedules(
            vec!["tasks".into()],
            "owner-b".into(),
            now,
            now + 60_000,
            32,
        )
        .await
        .unwrap();
    assert!(again.is_empty());

    // A failed visit releases without advancing, so the row is due again.
    assert!(
        store
            .release_schedule("id-bulk000", "tasks", "owner-a", now)
            .await
            .unwrap()
    );
    let retried = store
        .claim_due_schedules(
            vec!["tasks".into()],
            "owner-b".into(),
            now,
            now + 60_000,
            32,
        )
        .await
        .unwrap();
    assert_eq!(retried.len(), 1);
}
