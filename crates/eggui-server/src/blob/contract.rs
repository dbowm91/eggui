//! H014: the contract suite every blob backend must pass.
//!
//! A backend-neutral suite cannot mutate stored bytes through the trait, so
//! it checks that mismatched writes are refused and that correctly stored
//! bytes pass verification. The local backend separately tests on-disk
//! tampering and confirms that its verified read refuses corrupted bytes.

use std::sync::atomic::{AtomicU64, Ordering};

use super::{BlobError, BlobStore, ByteRange, object_key, sha256_hex};

static CONTRACT_RUN_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Run the contract against one backend.
pub async fn run_contract(store: &dyn BlobStore) -> Result<(), String> {
    let run_id = CONTRACT_RUN_COUNTER.fetch_add(1, Ordering::Relaxed);
    let namespace = format!("contract-{}-{run_id}", std::process::id());
    let account_a = format!("{namespace}-a");
    let account_b = format!("{namespace}-b");
    let mut keys = Vec::new();

    let result = run_checks(store, &account_a, &account_b, &mut keys).await;
    for key in keys {
        let _ = store.delete(&key).await;
    }
    result
}

async fn run_checks(
    store: &dyn BlobStore,
    account_a: &str,
    account_b: &str,
    keys: &mut Vec<String>,
) -> Result<(), String> {
    let primary = format!("primary blob for {account_a}").into_bytes();
    let primary_hash = sha256_hex(&primary);
    let primary_key = object_key(account_a, &primary_hash);
    keys.push(primary_key.clone());
    let primary_stat = store
        .put(&primary_key, &primary, &primary_hash)
        .await
        .map_err(|error| format!("put-then-get setup failed: {error}"))?;
    if primary_stat.bytes != primary.len() as u64 {
        return Err("put-then-get: put stat reported the wrong byte length".into());
    }
    if store
        .get(&primary_key)
        .await
        .map_err(|error| format!("put-then-get read failed: {error}"))?
        != primary
    {
        return Err("put-then-get: returned bytes differ from the written bytes".into());
    }

    let stat = store
        .stat(&primary_key)
        .await
        .map_err(|error| format!("stat byte length failed: {error}"))?;
    if stat.bytes != primary.len() as u64 {
        return Err("stat byte length: stat reported the wrong length".into());
    }
    if stat.sha256.as_deref() != Some(primary_hash.as_str()) {
        return Err("stat hash: stat did not report the hash named by the key".into());
    }

    if store
        .get_verified(&primary_key)
        .await
        .map_err(|error| format!("verified good-object read failed: {error}"))?
        != primary
    {
        return Err("verified good-object read returned different bytes".into());
    }

    let wrong_bytes = format!("wrong bytes for {account_a}").into_bytes();
    let wrong_hash = sha256_hex(&wrong_bytes);
    match store.put(&primary_key, &wrong_bytes, &wrong_hash).await {
        Err(BlobError::HashMismatch { .. }) => {}
        Err(error) => {
            return Err(format!(
                "mismatched put: expected HashMismatch, got {error}"
            ));
        }
        Ok(_) => {
            return Err("mismatched put: backend accepted bytes under a different hash".into());
        }
    }
    if store
        .get(&primary_key)
        .await
        .map_err(|error| format!("mismatched put preservation read failed: {error}"))?
        != primary
    {
        return Err("mismatched put: rejected write changed the existing object".into());
    }

    let start = 2_u64;
    let end = 7_u64;
    let range = store
        .get_range(&primary_key, ByteRange::new(start, end))
        .await
        .map_err(|error| format!("inclusive range read failed: {error}"))?;
    if range != primary[start as usize..=end as usize] {
        return Err("inclusive range read returned the wrong bytes".into());
    }
    let past_end = primary.len() as u64;
    match store
        .get_range(&primary_key, ByteRange::new(past_end, past_end))
        .await
    {
        Err(BlobError::Invalid(_)) => {}
        Err(error) => return Err(format!("range past end: expected Invalid, got {error}")),
        Ok(_) => return Err("range past end: backend returned a short or empty read".into()),
    }

    let secondary = format!("secondary blob for {account_a}").into_bytes();
    let secondary_hash = sha256_hex(&secondary);
    let secondary_key = object_key(account_a, &secondary_hash);
    keys.push(secondary_key.clone());
    store
        .put(&secondary_key, &secondary, &secondary_hash)
        .await
        .map_err(|error| format!("list-prefix setup failed: {error}"))?;

    let other_account_key = object_key(account_b, &primary_hash);
    keys.push(other_account_key.clone());
    store
        .put(&other_account_key, &primary, &primary_hash)
        .await
        .map_err(|error| format!("per-account isolation setup failed: {error}"))?;
    if other_account_key == primary_key
        || store
            .get(&other_account_key)
            .await
            .map_err(|error| format!("other-account read failed: {error}"))?
            != primary
    {
        return Err("per-account isolation: same bytes were not stored under separate keys".into());
    }

    let mut expected_a = vec![primary_key.clone(), secondary_key.clone()];
    expected_a.sort();
    let listed_a = store
        .list_prefix(&format!("accounts/{account_a}/attachments/"))
        .await
        .map_err(|error| format!("account-scoped list-prefix failed: {error}"))?;
    let listed_keys_a: Vec<_> = listed_a.iter().map(|object| object.key.clone()).collect();
    if listed_keys_a != expected_a {
        return Err(format!(
            "list-prefix exact/account isolation: expected {expected_a:?}, got {listed_keys_a:?}"
        ));
    }
    let listed_b = store
        .list_prefix(&format!("accounts/{account_b}/attachments/"))
        .await
        .map_err(|error| format!("other-account list-prefix failed: {error}"))?;
    if listed_b.len() != 1 || listed_b[0].key != other_account_key {
        return Err("list-prefix account isolation: another account's objects were listed".into());
    }

    let deleted = store
        .delete(&secondary_key)
        .await
        .map_err(|error| format!("delete existing object failed: {error}"))?;
    if !deleted {
        return Err("delete existing object: expected true".into());
    }
    let deleted_again = store
        .delete(&secondary_key)
        .await
        .map_err(|error| format!("delete missing object failed: {error}"))?;
    if deleted_again {
        return Err("delete missing object: expected false".into());
    }

    let missing_key = object_key(account_a, &sha256_hex(b"missing contract object"));
    match store.stat(&missing_key).await {
        Err(BlobError::NotFound(_)) => {}
        Err(error) => {
            return Err(format!(
                "stat missing object: expected NotFound, got {error}"
            ));
        }
        Ok(_) => return Err("stat missing object: backend returned an object".into()),
    }
    match store.get(&missing_key).await {
        Err(BlobError::NotFound(_)) => {}
        Err(error) => {
            return Err(format!(
                "get missing object: expected NotFound, got {error}"
            ));
        }
        Ok(_) => return Err("get missing object: backend returned bytes".into()),
    }

    let invalid_keys = ["../../etc/passwd", "/etc/passwd", "malformed/blob-key"];
    let invalid_hash = sha256_hex(b"invalid key probe");
    for invalid_key in invalid_keys {
        if !is_invalid(
            store
                .put(invalid_key, b"invalid key probe", &invalid_hash)
                .await,
        ) {
            return Err(format!("invalid-key put {invalid_key:?}: expected Invalid"));
        }
        if !is_invalid(store.get(invalid_key).await) {
            return Err(format!("invalid-key get {invalid_key:?}: expected Invalid"));
        }
        if !is_invalid(store.get_verified(invalid_key).await) {
            return Err(format!(
                "invalid-key verified get {invalid_key:?}: expected Invalid"
            ));
        }
        if !is_invalid(store.get_range(invalid_key, ByteRange::new(0, 0)).await) {
            return Err(format!(
                "invalid-key range {invalid_key:?}: expected Invalid"
            ));
        }
        if !is_invalid(store.delete(invalid_key).await) {
            return Err(format!(
                "invalid-key delete {invalid_key:?}: expected Invalid"
            ));
        }
        if !is_invalid(store.stat(invalid_key).await) {
            return Err(format!(
                "invalid-key stat {invalid_key:?}: expected Invalid"
            ));
        }
    }

    Ok(())
}

fn is_invalid<T>(result: Result<T, BlobError>) -> bool {
    matches!(result, Err(BlobError::Invalid(_)))
}
