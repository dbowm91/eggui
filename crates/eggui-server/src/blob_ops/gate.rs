//! Server-side attachment-object integration gate.

use std::{collections::HashMap, path::Path, sync::Arc};

use async_trait::async_trait;
use eggui_control::{AttachmentObject, ControlStore};
use tempfile::TempDir;

use crate::blob::{
    BlobError, BlobStore, ObjectStat, local::LocalBlobStore, object_key, sha256_hex,
};
use crate::blob_ops::{backup, doctor, gc, migrate};
use axum::http::StatusCode;

async fn control_store(directory: &TempDir) -> ControlStore {
    ControlStore::open(directory.path().join("control.sqlite3"))
        .await
        .expect("open temporary SQLite control store")
}

async fn make_legacy_attachment(directory: &Path, bytes: &[u8]) -> (String, String) {
    tokio::fs::create_dir_all(directory)
        .await
        .expect("create legacy attachment directory");
    let id = uuid::Uuid::new_v4().to_string();
    let hash = sha256_hex(bytes);
    tokio::fs::write(directory.join(format!("{id}.blob")), bytes)
        .await
        .expect("write legacy object");
    let sidecar = serde_json::json!({
        "id": id,
        "name": "fixture.txt",
        "media_type": "text/plain",
        "bytes": bytes.len(),
        "sha256": hash,
        "kind": "text"
    });
    tokio::fs::write(
        directory.join(format!("{id}.json")),
        serde_json::to_vec(&sidecar).expect("serialize sidecar"),
    )
    .await
    .expect("write legacy sidecar");
    (id, hash)
}

async fn record_object(
    control: &ControlStore,
    account_id: &str,
    sha256: &str,
    bytes: usize,
    backend: &str,
) {
    control
        .record_attachment_object(&AttachmentObject {
            account_id: account_id.to_owned(),
            sha256: sha256.to_owned(),
            bytes: bytes as i64,
            backend: backend.to_owned(),
            created_at_ms: eggui_control::now_ms(),
        })
        .await
        .expect("record attachment object");
}

struct PutFailureStore {
    inner: LocalBlobStore,
}

#[async_trait]
impl BlobStore for PutFailureStore {
    async fn put(&self, _key: &str, _bytes: &[u8], _sha256: &str) -> Result<ObjectStat, BlobError> {
        Err(BlobError::Backend("injected put failure".to_owned()))
    }

    async fn put_file(
        &self,
        _key: &str,
        _path: &Path,
        _sha256: &str,
        _len: u64,
    ) -> Result<ObjectStat, BlobError> {
        Err(BlobError::Backend("injected put failure".to_owned()))
    }

    async fn get(&self, key: &str) -> Result<Vec<u8>, BlobError> {
        self.inner.get(key).await
    }

    async fn get_verified(&self, key: &str) -> Result<Vec<u8>, BlobError> {
        self.inner.get_verified(key).await
    }

    async fn get_range(
        &self,
        key: &str,
        range: crate::blob::ByteRange,
    ) -> Result<Vec<u8>, BlobError> {
        self.inner.get_range(key, range).await
    }

    async fn delete(&self, key: &str) -> Result<bool, BlobError> {
        self.inner.delete(key).await
    }

    async fn stat(&self, key: &str) -> Result<ObjectStat, BlobError> {
        self.inner.stat(key).await
    }

    async fn list_prefix(&self, prefix: &str) -> Result<Vec<ObjectStat>, BlobError> {
        self.inner.list_prefix(prefix).await
    }
}

#[tokio::test]
async fn blob_ops_migration_is_verified_and_resumable() {
    let control_directory = tempfile::tempdir().expect("control directory");
    let control = control_store(&control_directory).await;
    let source_directory = tempfile::tempdir().expect("source attachments");
    let target_directory = tempfile::tempdir().expect("target blobs");
    let source = source_directory.path().join("attachments");
    let target = LocalBlobStore::new(target_directory.path());
    let account_id = "blob-ops-migration";
    control
        .set_server_setting("attachment_backend/blob-ops-migration", "local")
        .await
        .expect("select the source backend");
    let (_, first_hash) = make_legacy_attachment(&source, b"first migration object").await;
    let (_, second_hash) = make_legacy_attachment(&source, b"second migration object").await;

    let first = migrate::migrate_account(&control, account_id, &source, &target, "s3")
        .await
        .expect("first migration report");
    assert_eq!(first.copied, 2);
    assert_eq!(first.skipped, 0);
    assert_eq!(first.failed, 0);
    assert!(first.backend_switched);
    assert_eq!(
        control
            .server_setting("attachment_backend/blob-ops-migration")
            .await
            .unwrap()
            .as_deref(),
        Some("s3")
    );
    for hash in [&first_hash, &second_hash] {
        let key = object_key(account_id, hash);
        assert!(target.get_verified(&key).await.is_ok());
        assert_eq!(
            control
                .attachment_object(account_id, hash)
                .await
                .unwrap()
                .unwrap()
                .backend,
            "s3"
        );
    }

    let second = migrate::migrate_account(&control, account_id, &source, &target, "s3")
        .await
        .expect("resumed migration report");
    assert_eq!(second.copied, 0);
    assert_eq!(second.skipped, 2);
    assert_eq!(second.failed, 0);
}

#[tokio::test]
async fn blob_ops_failed_copy_keeps_previous_backend_and_names_hash() {
    let control_directory = tempfile::tempdir().expect("control directory");
    let control = control_store(&control_directory).await;
    let source_directory = tempfile::tempdir().expect("source attachments");
    let target_directory = tempfile::tempdir().expect("target blobs");
    let source = source_directory.path().join("attachments");
    let bytes = b"copy fails for this hash";
    let (_, hash) = make_legacy_attachment(&source, bytes).await;
    control
        .set_server_setting("attachment_backend/blob-ops-copy-failure", "local")
        .await
        .expect("select local backend");
    let target = PutFailureStore {
        inner: LocalBlobStore::new(target_directory.path()),
    };

    let report =
        migrate::migrate_account(&control, "blob-ops-copy-failure", &source, &target, "s3")
            .await
            .expect("migration report");
    assert_eq!(report.failed, 1);
    assert_eq!(report.failures[0].sha256, hash);
    assert!(!report.backend_switched);
    assert_eq!(
        control
            .server_setting("attachment_backend/blob-ops-copy-failure")
            .await
            .unwrap()
            .as_deref(),
        Some("local")
    );
}

#[tokio::test]
async fn blob_ops_source_hash_mismatch_is_refused_before_target_put() {
    let control_directory = tempfile::tempdir().expect("control directory");
    let control = control_store(&control_directory).await;
    let source_directory = tempfile::tempdir().expect("source attachments");
    let target_directory = tempfile::tempdir().expect("target blobs");
    let source = source_directory.path().join("attachments");
    let (id, hash) = make_legacy_attachment(&source, b"expected source bytes").await;
    tokio::fs::write(source.join(format!("{id}.blob")), b"tampered source bytes")
        .await
        .expect("tamper source object");
    control
        .set_server_setting("attachment_backend/blob-ops-hash-mismatch", "local")
        .await
        .expect("select local backend");
    let target = LocalBlobStore::new(target_directory.path());

    let report =
        migrate::migrate_account(&control, "blob-ops-hash-mismatch", &source, &target, "s3")
            .await
            .expect("migration report");
    assert_eq!(report.failed, 1);
    assert_eq!(report.failures[0].sha256, hash);
    assert!(matches!(
        target
            .get(&object_key("blob-ops-hash-mismatch", &hash))
            .await,
        Err(BlobError::NotFound(_))
    ));
    assert_eq!(
        control
            .server_setting("attachment_backend/blob-ops-hash-mismatch")
            .await
            .unwrap()
            .as_deref(),
        Some("local")
    );
}

#[tokio::test]
async fn blob_ops_doctor_reports_missing_and_mismatched_objects() {
    let control_directory = tempfile::tempdir().expect("control directory");
    let control = control_store(&control_directory).await;
    let target_directory = tempfile::tempdir().expect("target blobs");
    let target = Arc::new(LocalBlobStore::new(target_directory.path()));
    let account_id = "blob-ops-doctor";
    control
        .set_server_setting("attachment_backend/blob-ops-doctor", "local")
        .await
        .expect("select local backend");
    let missing_bytes = b"missing doctor object";
    let missing_hash = sha256_hex(missing_bytes);
    record_object(
        &control,
        account_id,
        &missing_hash,
        missing_bytes.len(),
        "local",
    )
    .await;
    let corrupt_bytes = b"corrupted doctor object";
    let corrupt_hash = sha256_hex(corrupt_bytes);
    let corrupt_key = object_key(account_id, &corrupt_hash);
    target
        .put(&corrupt_key, corrupt_bytes, &corrupt_hash)
        .await
        .expect("write the object before corrupting it");
    tokio::fs::write(
        target_directory.path().join(&corrupt_key),
        b"tampered bytes",
    )
    .await
    .expect("corrupt stored object");
    record_object(
        &control,
        account_id,
        &corrupt_hash,
        corrupt_bytes.len(),
        "local",
    )
    .await;
    let stores: HashMap<String, Arc<dyn BlobStore>> =
        HashMap::from([("local".to_owned(), target as Arc<dyn BlobStore>)]);

    let report = doctor::doctor_account(&control, account_id, &stores)
        .await
        .expect("doctor report");
    assert_eq!(report.missing, vec![missing_hash]);
    assert_eq!(report.mismatched.len(), 1);
    assert_eq!(report.mismatched[0].sha256, corrupt_hash);
    assert!(!report.backend_unreachable);
}

#[tokio::test]
async fn blob_ops_gc_deletes_only_unreferenced_objects() {
    let control_directory = tempfile::tempdir().expect("control directory");
    let control = control_store(&control_directory).await;
    let blob_directory = tempfile::tempdir().expect("blob store");
    let content_directory = tempfile::tempdir().expect("account content store");
    let store = LocalBlobStore::new(blob_directory.path());
    let account_id = "blob-ops-gc";
    let now = eggui_control::now_ms();
    control
        .insert_account(&eggui_control::Account {
            id: account_id.to_owned(),
            username: "blob-ops-gc@example.test".to_owned(),
            display_name: account_id.to_owned(),
            password_hash: "test-hash".to_owned(),
            role: "admin".to_owned(),
            role_id: "admin".to_owned(),
            state: "active".to_owned(),
            data_root: content_directory.path().to_string_lossy().into_owned(),
            disabled_at_ms: None,
            must_change_password: false,
            created_at_ms: now,
            updated_at_ms: now,
            last_login_at_ms: None,
        })
        .await
        .expect("create GC account");
    let content = eggui_store::Store::open(content_directory.path().join("eggui.sqlite3"))
        .await
        .expect("open account content store");

    let referenced_bytes = b"referenced attachment bytes";
    let referenced_hash = sha256_hex(referenced_bytes);
    let referenced_key = object_key(account_id, &referenced_hash);
    store
        .put(&referenced_key, referenced_bytes, &referenced_hash)
        .await
        .expect("write referenced object");
    record_object(
        &control,
        account_id,
        &referenced_hash,
        referenced_bytes.len(),
        "local",
    )
    .await;
    let attachment_id = "gc-page-reference";
    content
        .register_attachment(
            attachment_id.to_owned(),
            "referenced.txt".to_owned(),
            "text/plain".to_owned(),
            referenced_bytes.len(),
            referenced_hash.clone(),
            "text".to_owned(),
        )
        .await
        .expect("register referenced attachment");
    let page = content
        .create_page(
            "gc-reference-page".to_owned(),
            None,
            "GC reference page".to_owned(),
            String::new(),
        )
        .await
        .expect("create referencing page");
    content
        .attach_page_asset(page.id, attachment_id.to_owned(), 0, None)
        .await
        .expect("attach file to page");

    let referenced_report = gc::delete_object(
        &store,
        &control,
        account_id,
        &referenced_hash,
        &crate::blob_ops::cache::BlobReadCache::default(),
    )
    .await
    .expect("referenced GC report");
    assert!(!referenced_report.object_deleted);
    assert!(!referenced_report.row_deleted);
    assert!(referenced_report.skipped_referenced);
    assert!(referenced_report.failure.is_none());
    assert!(store.get(&referenced_key).await.is_ok());
    assert!(
        control
            .attachment_object(account_id, &referenced_hash)
            .await
            .unwrap()
            .is_some()
    );

    let unreferenced_bytes = b"unreferenced attachment bytes";
    let unreferenced_hash = sha256_hex(unreferenced_bytes);
    let unreferenced_key = object_key(account_id, &unreferenced_hash);
    store
        .put(&unreferenced_key, unreferenced_bytes, &unreferenced_hash)
        .await
        .expect("write unreferenced object");
    record_object(
        &control,
        account_id,
        &unreferenced_hash,
        unreferenced_bytes.len(),
        "local",
    )
    .await;

    let report = gc::delete_object(
        &store,
        &control,
        account_id,
        &unreferenced_hash,
        &crate::blob_ops::cache::BlobReadCache::default(),
    )
    .await
    .expect("unreferenced GC report");
    assert!(report.object_deleted);
    assert!(report.row_deleted);
    assert!(!report.skipped_referenced);
    assert!(report.failure.is_none());
    assert!(matches!(
        store.get(&unreferenced_key).await,
        Err(BlobError::NotFound(_))
    ));
    assert!(
        control
            .attachment_object(account_id, &unreferenced_hash)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn blob_ops_s3_backup_is_byte_less_and_restore_lists_missing_hashes() {
    let control_directory = tempfile::tempdir().expect("control directory");
    let control = control_store(&control_directory).await;
    let account_id = "blob-ops-backup";
    let bytes = b"S3 account attachment";
    let hash = sha256_hex(bytes);
    control
        .set_server_setting("attachment_backend/blob-ops-backup", "s3")
        .await
        .expect("select S3 backend");
    record_object(&control, account_id, &hash, bytes.len(), "s3").await;

    let summary = backup::backup_attachment_summary(&control, account_id)
        .await
        .expect("backup summary");
    assert_eq!(summary.backend, "s3");
    assert_eq!(summary.object_count, 1);
    assert_eq!(summary.total_bytes, bytes.len() as i64);
    assert!(!backup::backup_carries_attachment_bytes(&summary.backend));

    let empty_directory = tempfile::tempdir().expect("empty restore target");
    let target = LocalBlobStore::new(empty_directory.path());
    let restore = backup::verify_restore(&target, &control, account_id)
        .await
        .expect("restore verification");
    assert_eq!(restore.missing, vec![hash]);
}

#[tokio::test]
async fn blob_ops_local_store_passes_shared_contract() {
    let directory = tempfile::tempdir().expect("local blob store");
    let store = LocalBlobStore::new(directory.path());
    crate::blob::contract::run_contract(&store)
        .await
        .expect("local store contract");
}

#[tokio::test]
async fn blob_ops_s3_contract_and_migration_run_when_enabled() {
    if std::env::var_os("EGGUI_TEST_S3").is_none() {
        println!("skipped live S3 blob_ops gate: EGGUI_TEST_S3 is unset");
        return;
    }
    let endpoint = std::env::var("EGGUI_TEST_S3_ENDPOINT")
        .unwrap_or_else(|_| "http://127.0.0.1:9000".to_owned());
    let bucket = std::env::var("EGGUI_TEST_S3_BUCKET").unwrap_or_else(|_| "eggui-test".to_owned());
    let access_key =
        std::env::var("EGGUI_TEST_S3_ACCESS_KEY").unwrap_or_else(|_| "minioadmin".to_owned());
    let secret_key =
        std::env::var("EGGUI_TEST_S3_SECRET_KEY").unwrap_or_else(|_| "minioadmin".to_owned());
    let mut config = crate::blob::s3::S3Config::new(bucket, "us-east-1");
    config.endpoint = Some(endpoint);
    config.access_key_id = Some(access_key);
    config.secret_access_key = Some(secret_key);
    let target = crate::blob::s3::S3BlobStore::connect(config)
        .expect("connect configured S3-compatible test bucket");
    crate::blob::contract::run_contract(&target)
        .await
        .expect("S3 store contract");

    let control_directory = tempfile::tempdir().expect("control directory");
    let control = control_store(&control_directory).await;
    let source_directory = tempfile::tempdir().expect("source attachments");
    let source = source_directory.path().join("attachments");
    let account_id = format!("blob-ops-s3-{}", uuid::Uuid::new_v4());
    control
        .set_server_setting(&format!("attachment_backend/{account_id}"), "local")
        .await
        .expect("select source backend");
    let (_, hash) = make_legacy_attachment(&source, b"live S3 migration fixture").await;
    let report = migrate::migrate_account(&control, &account_id, &source, &target, "s3")
        .await
        .expect("S3 migration report");
    assert_eq!(report.copied, 1);
    assert!(
        target
            .get_verified(&object_key(&account_id, &hash))
            .await
            .is_ok()
    );

    for object in target
        .list_prefix(&format!("accounts/{account_id}/attachments/"))
        .await
        .expect("list test migration objects")
    {
        target
            .delete(&object.key)
            .await
            .expect("delete test migration object");
    }
}

/// The bucket store the live gate uses, when one is configured.
fn live_bucket_store() -> Option<Arc<crate::blob::s3::S3BlobStore>> {
    std::env::var_os("EGGUI_TEST_S3")?;
    let endpoint = std::env::var("EGGUI_TEST_S3_ENDPOINT")
        .unwrap_or_else(|_| "http://127.0.0.1:9000".to_owned());
    let bucket = std::env::var("EGGUI_TEST_S3_BUCKET").unwrap_or_else(|_| "eggui-test".to_owned());
    let access_key =
        std::env::var("EGGUI_TEST_S3_ACCESS_KEY").unwrap_or_else(|_| "minioadmin".to_owned());
    let secret_key =
        std::env::var("EGGUI_TEST_S3_SECRET_KEY").unwrap_or_else(|_| "minioadmin".to_owned());
    let mut config = crate::blob::s3::S3Config::new(bucket, "us-east-1");
    config.endpoint = Some(endpoint);
    config.access_key_id = Some(access_key);
    config.secret_access_key = Some(secret_key);
    Some(Arc::new(
        crate::blob::s3::S3BlobStore::connect(config).expect("connect the configured test bucket"),
    ))
}

/// An account on the bucket backend keeps its bytes out of the node's
/// attachment directory, and a deleted attachment leaves the bucket.
#[tokio::test]
async fn blob_ops_bucket_account_keeps_its_bytes_out_of_the_node_directory() {
    let Some(bucket) = live_bucket_store() else {
        println!("skipped live bucket gate: EGGUI_TEST_S3 is unset");
        return;
    };
    let store: Arc<dyn BlobStore> = bucket.clone();
    let control_directory = tempfile::tempdir().expect("control directory");
    let control = control_store(&control_directory).await;
    let content_directory = tempfile::tempdir().expect("content directory");
    let content = eggui_store::Store::open(content_directory.path().join("eggui.sqlite3"))
        .await
        .expect("open the account content store");
    let attachments_directory = tempfile::tempdir().expect("attachment directory");
    let account_id = format!("bucket-account-{}", uuid::Uuid::new_v4());
    control
        .set_server_setting(&format!("attachment_backend/{account_id}"), "s3")
        .await
        .expect("select the bucket backend");

    let attachments = crate::AttachmentStore::with_backend(
        attachments_directory.path().to_path_buf(),
        crate::AttachmentBackend {
            name: "s3".to_owned(),
            store: Some(store.clone()),
            account_id: account_id.clone(),
            content: content.clone(),
            control: control.clone().into(),
            cache: Arc::new(crate::blob_ops::cache::BlobReadCache::default()),
            pending: Arc::new(crate::blob_ops::pending::PendingPublications::new()),
        },
    );

    let record = attachments
        .put(
            "note.txt".to_owned(),
            "text/plain".to_owned(),
            b"bytes that live in the bucket",
        )
        .await
        .expect("store the attachment in the bucket");
    content
        .register_attachment(
            record.id.clone(),
            record.name.clone(),
            record.media_type.clone(),
            record.bytes,
            record.sha256.clone(),
            record.kind().as_str().to_owned(),
        )
        .await
        .expect("register the attachment");

    // The node's attachment directory holds no bytes for this account.
    let mut entries = tokio::fs::read_dir(attachments_directory.path())
        .await
        .expect("scan the node's attachment directory");
    let mut local_files = 0usize;
    while let Some(entry) = entries
        .next_entry()
        .await
        .expect("scan the node's attachment directory")
    {
        if entry.file_name().to_string_lossy().ends_with(".blob") {
            local_files += 1;
        }
    }
    assert_eq!(local_files, 0, "the node kept an attachment byte file");

    // The bytes are in the bucket, under the account's own key.
    let key = object_key(&account_id, &record.sha256);
    assert_eq!(
        store
            .get_verified(&key)
            .await
            .expect("read the object from the bucket"),
        b"bytes that live in the bucket"
    );

    // The read path serves the same bytes.
    let (read_record, bytes) = attachments
        .get(&record.id)
        .await
        .expect("read the attachment back");
    assert_eq!(bytes, b"bytes that live in the bucket");
    assert_eq!(read_record.sha256, record.sha256);

    // The control plane knows the object.
    let object = control
        .attachment_object(&account_id, &record.sha256)
        .await
        .expect("read the object row")
        .expect("the object row exists");
    assert_eq!(object.backend, "s3");
    assert_eq!(object.bytes, record.bytes as i64);

    // The delete removes the object and the row once the content row is
    // unregistered (the metadata is captured before the row is gone).
    let meta = content
        .unregister_attachment_returning_meta(record.id.clone())
        .await
        .expect("unregister the attachment")
        .expect("the attachment row exists");
    assert!(
        attachments
            .delete_meta(&meta)
            .await
            .expect("delete the attachment")
    );
    assert!(matches!(store.get(&key).await, Err(BlobError::NotFound(_))));
    assert!(
        control
            .attachment_object(&account_id, &record.sha256)
            .await
            .expect("read the object row")
            .is_none()
    );
}

/// A corrupted object is refused with its own code and is never
/// served.
#[tokio::test]
async fn blob_ops_backend_refuses_a_corrupted_object() {
    let control_directory = tempfile::tempdir().expect("control directory");
    let control = control_store(&control_directory).await;
    let content_directory = tempfile::tempdir().expect("content directory");
    let content = eggui_store::Store::open(content_directory.path().join("eggui.sqlite3"))
        .await
        .expect("open the account content store");
    let blob_directory = tempfile::tempdir().expect("blob directory");
    let store: Arc<dyn BlobStore> = Arc::new(LocalBlobStore::new(blob_directory.path()));
    let attachments_directory = tempfile::tempdir().expect("attachment directory");
    let account_id = format!("corrupt-account-{}", uuid::Uuid::new_v4());

    let attachments = crate::AttachmentStore::with_backend(
        attachments_directory.path().to_path_buf(),
        crate::AttachmentBackend {
            name: "s3".to_owned(),
            store: Some(store.clone()),
            account_id: account_id.clone(),
            content: content.clone(),
            control: control.clone().into(),
            cache: Arc::new(crate::blob_ops::cache::BlobReadCache::default()),
            pending: Arc::new(crate::blob_ops::pending::PendingPublications::new()),
        },
    );
    let record = attachments
        .put(
            "note.txt".to_owned(),
            "text/plain".to_owned(),
            b"the original bytes",
        )
        .await
        .expect("store the attachment");
    content
        .register_attachment(
            record.id.clone(),
            record.name.clone(),
            record.media_type.clone(),
            record.bytes,
            record.sha256.clone(),
            record.kind().as_str().to_owned(),
        )
        .await
        .expect("register the attachment");

    // The object behind the key is replaced with different bytes.
    let key = object_key(&account_id, &record.sha256);
    tokio::fs::write(blob_directory.path().join(&key), b"tampered bytes")
        .await
        .expect("corrupt the stored object");

    let error = attachments
        .get_checked(&record.id)
        .await
        .expect_err("the corrupted object is refused");
    assert_eq!(error.code, "attachment_hash_mismatch");
    assert_eq!(error.status, StatusCode::INTERNAL_SERVER_ERROR);
}

/// Whether some bytes contain a marker.
fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

/// The control plane keeps the backend mode and never a credential.
///
/// Bucket credentials come from the environment or a private file. The
/// control plane stores only which backend an account uses, so the durable
/// state of the installation holds no secret to leak in a backup, an
/// export or a database dump.
#[tokio::test]
async fn blob_ops_control_plane_keeps_no_bucket_credential() {
    let control_directory = tempfile::tempdir().expect("control directory");
    let control = control_store(&control_directory).await;
    let account_id = "blob-ops-credential";
    let key = format!("attachment_backend/{account_id}");
    control
        .set_server_setting(&key, "s3")
        .await
        .expect("select the bucket backend");

    // The stored value is the backend mode and nothing else.
    assert_eq!(
        control
            .server_setting(&key)
            .await
            .expect("read the backend setting")
            .as_deref(),
        Some("s3")
    );

    // No secret material reaches the control database file.
    let database = std::fs::read(control_directory.path().join("control.sqlite3"))
        .expect("read the control database file");
    for marker in [
        "minioadmin",
        "secret_access_key",
        "access_key_id",
        "AWS_SECRET_ACCESS_KEY",
        "x-amz-signature",
    ] {
        assert!(
            !contains_bytes(&database, marker.as_bytes()),
            "the control database holds {marker}"
        );
    }
}
/// An attachment written before the account moved to the bucket is
/// still readable from the node's directory.
#[tokio::test]
async fn blob_ops_backend_reads_a_pre_migration_attachment_from_the_node() {
    let control_directory = tempfile::tempdir().expect("control directory");
    let control = control_store(&control_directory).await;
    let content_directory = tempfile::tempdir().expect("content directory");
    let content = eggui_store::Store::open(content_directory.path().join("eggui.sqlite3"))
        .await
        .expect("open the account content store");
    let blob_directory = tempfile::tempdir().expect("blob directory");
    let store: Arc<dyn BlobStore> = Arc::new(LocalBlobStore::new(blob_directory.path()));
    let attachments_directory = tempfile::tempdir().expect("attachment directory");
    let account_id = format!("fallback-account-{}", uuid::Uuid::new_v4());

    let attachments = crate::AttachmentStore::with_backend(
        attachments_directory.path().to_path_buf(),
        crate::AttachmentBackend {
            name: "s3".to_owned(),
            store: Some(store.clone()),
            account_id: account_id.clone(),
            content: content.clone(),
            control: control.clone().into(),
            cache: Arc::new(crate::blob_ops::cache::BlobReadCache::default()),
            pending: Arc::new(crate::blob_ops::pending::PendingPublications::new()),
        },
    );

    // The attachment predates the migration: it lives in the node's
    // directory with its sidecar.
    let legacy = make_legacy_attachment(attachments_directory.path(), b"legacy bytes").await;
    content
        .register_attachment(
            legacy.0.clone(),
            "fixture.txt".to_owned(),
            "text/plain".to_owned(),
            b"legacy bytes".len(),
            legacy.1.clone(),
            "text".to_owned(),
        )
        .await
        .expect("register the legacy attachment");

    let (record, bytes) = attachments
        .get(&legacy.0)
        .await
        .expect("the legacy attachment is still readable");
    assert_eq!(bytes, b"legacy bytes");
    assert_eq!(record.sha256, legacy.1);
}

// ---------------------------------------------------------------------------
// Negative-proof and corrective gates.
// ---------------------------------------------------------------------------

async fn h020_bucket_state_with_cache(
    backend_store: Option<Arc<dyn BlobStore>>,
    cache: Arc<crate::blob_ops::cache::BlobReadCache>,
) -> (tempfile::TempDir, crate::AppState) {
    let directory = tempfile::tempdir().expect("state directory");
    let providers =
        eggui_integrations::ProviderManager::open(directory.path().join("providers.toml"))
            .await
            .expect("open providers");
    let store = eggui_store::Store::open(directory.path().join("eggui.sqlite3"))
        .await
        .expect("open content store");
    let mut state = crate::AppState::new("127.0.0.1:1", providers, store);
    let attachments_directory = directory.path().join("attachments");
    std::fs::create_dir_all(&attachments_directory).expect("attachment directory");
    state.attachments = crate::AttachmentStore::with_backend(
        attachments_directory,
        crate::AttachmentBackend {
            name: "s3".to_owned(),
            store: backend_store,
            account_id: "local".to_owned(),
            content: state.store.clone(),
            control: state.auth.control.clone(),
            cache,
            pending: Arc::new(crate::blob_ops::pending::PendingPublications::new()),
        },
    );
    (directory, state)
}

async fn h020_bucket_state(
    backend_store: Option<Arc<dyn BlobStore>>,
) -> (tempfile::TempDir, crate::AppState) {
    h020_bucket_state_with_cache(
        backend_store,
        Arc::new(crate::blob_ops::cache::BlobReadCache::default()),
    )
    .await
}

async fn h020_local_bucket_store(directory: &Path) -> Arc<LocalBlobStore> {
    let bucket_directory = directory.join("bucket");
    std::fs::create_dir_all(&bucket_directory).expect("bucket directory");
    Arc::new(LocalBlobStore::new(bucket_directory))
}

async fn h020_put_registered(state: &crate::AppState, bytes: &[u8]) -> crate::AttachmentRecord {
    let record = state
        .attachments
        .put("note.txt".to_owned(), "text/plain".to_owned(), bytes)
        .await
        .expect("put attachment in bucket");
    state
        .store
        .register_attachment(
            record.id.clone(),
            record.name.clone(),
            record.media_type.clone(),
            record.bytes,
            record.sha256.clone(),
            record.kind().as_str().to_owned(),
        )
        .await
        .expect("register attachment");
    record
}

async fn h020_error_code(response: axum::response::Response) -> (StatusCode, String) {
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("read response body");
    let value: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
    let code = value
        .get("code")
        .and_then(|code| code.as_str())
        .or_else(|| {
            value
                .get("error")
                .and_then(|error| error.get("code"))
                .and_then(|code| code.as_str())
        })
        .unwrap_or_default()
        .to_owned();
    (status, code)
}

fn h020_local_blob_files(directory: &Path) -> usize {
    std::fs::read_dir(directory)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter(|entry| entry.file_name().to_string_lossy().ends_with(".blob"))
                .count()
        })
        .unwrap_or(0)
}

struct CountingBlobStore {
    inner: LocalBlobStore,
    gets: std::sync::atomic::AtomicUsize,
}

impl CountingBlobStore {
    fn new(root: &Path) -> Self {
        Self {
            inner: LocalBlobStore::new(root),
            gets: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    fn gets(&self) -> usize {
        self.gets.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[async_trait]
impl BlobStore for CountingBlobStore {
    async fn put(&self, key: &str, bytes: &[u8], sha256: &str) -> Result<ObjectStat, BlobError> {
        self.inner.put(key, bytes, sha256).await
    }

    async fn put_file(
        &self,
        key: &str,
        path: &Path,
        sha256: &str,
        len: u64,
    ) -> Result<ObjectStat, BlobError> {
        self.inner.put_file(key, path, sha256, len).await
    }

    async fn get(&self, key: &str) -> Result<Vec<u8>, BlobError> {
        self.inner.get(key).await
    }

    async fn get_verified(&self, key: &str) -> Result<Vec<u8>, BlobError> {
        self.gets.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.inner.get_verified(key).await
    }

    async fn get_range(
        &self,
        key: &str,
        range: crate::blob::ByteRange,
    ) -> Result<Vec<u8>, BlobError> {
        self.inner.get_range(key, range).await
    }

    async fn delete(&self, key: &str) -> Result<bool, BlobError> {
        self.inner.delete(key).await
    }

    async fn stat(&self, key: &str) -> Result<ObjectStat, BlobError> {
        self.inner.stat(key).await
    }

    async fn list_prefix(&self, prefix: &str) -> Result<Vec<ObjectStat>, BlobError> {
        self.inner.list_prefix(prefix).await
    }
}

#[tokio::test]
async fn blob_ops_attachment_http_delete_removes_bucket_object_and_row() {
    let directory = tempfile::tempdir().expect("state directory");
    let bucket = h020_local_bucket_store(directory.path()).await;
    let store: Arc<dyn BlobStore> = bucket.clone();
    let (_state_dir, state) = h020_bucket_state(Some(store)).await;
    let record = h020_put_registered(&state, b"http delete bytes").await;
    let key = object_key("local", &record.sha256);

    let response =
        crate::delete_attachment(state.clone(), axum::extract::Path(record.id.clone())).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    assert!(
        matches!(bucket.get(&key).await, Err(BlobError::NotFound(_))),
        "HTTP delete left the bucket object behind"
    );
    assert!(
        state
            .auth
            .control
            .attachment_object("local", &record.sha256)
            .await
            .unwrap()
            .is_none(),
        "HTTP delete left the attachment_objects row behind"
    );
    assert!(
        state
            .store
            .attachment_meta(record.id.clone())
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn blob_ops_attachment_shared_hash_survives_first_delete() {
    let directory = tempfile::tempdir().expect("state directory");
    let bucket = h020_local_bucket_store(directory.path()).await;
    let store: Arc<dyn BlobStore> = bucket.clone();
    let (_state_dir, state) = h020_bucket_state(Some(store)).await;
    let bytes = b"identical attachment bytes";
    let first = h020_put_registered(&state, bytes).await;
    let second = h020_put_registered(&state, bytes).await;
    assert_eq!(first.sha256, second.sha256);
    let key = object_key("local", &first.sha256);

    // Warm the cache so the shared read path is exercised too.
    let _ = state.attachments.get(&first.id).await.expect("first read");

    // Deleting the first attachment through the HTTP route keeps the shared
    // object, the catalogue row and the second attachment readable.
    let response =
        crate::delete_attachment(state.clone(), axum::extract::Path(first.id.clone())).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert!(
        bucket.get(&key).await.is_ok(),
        "the shared object was removed while another attachment referenced it"
    );
    assert!(
        state
            .auth
            .control
            .attachment_object("local", &first.sha256)
            .await
            .expect("read the object row")
            .is_some(),
        "the shared attachment_objects row was removed while another attachment referenced it"
    );
    let (_, second_bytes) = state
        .attachments
        .get(&second.id)
        .await
        .expect("the second attachment sharing the hash must remain readable");
    assert_eq!(second_bytes, bytes);
    assert!(
        state
            .attachments
            .blob_backend()
            .expect("backend")
            .cache
            .get("local", &first.sha256)
            .await
            .is_some(),
        "the cache entry must stay while another attachment references the hash"
    );

    // Deleting the last attachment removes the shared object, the catalogue
    // row and the cache entry.
    let response =
        crate::delete_attachment(state.clone(), axum::extract::Path(second.id.clone())).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert!(
        matches!(bucket.get(&key).await, Err(BlobError::NotFound(_))),
        "the last delete left the shared object behind"
    );
    assert!(
        state
            .auth
            .control
            .attachment_object("local", &first.sha256)
            .await
            .expect("read the object row")
            .is_none(),
        "the last delete left the shared catalogue row behind"
    );
    assert!(
        state
            .attachments
            .blob_backend()
            .expect("backend")
            .cache
            .get("local", &first.sha256)
            .await
            .is_none(),
        "the last delete did not invalidate the shared cache entry"
    );
}

#[tokio::test]
async fn blob_ops_attachment_in_use_delete_leaves_object_and_row() {
    let directory = tempfile::tempdir().expect("state directory");
    let bucket = h020_local_bucket_store(directory.path()).await;
    let store: Arc<dyn BlobStore> = bucket.clone();
    let (_state_dir, state) = h020_bucket_state(Some(store)).await;
    let record = h020_put_registered(&state, b"in use bytes").await;
    state
        .store
        .register_library_asset(eggui_store::NewLibraryAsset {
            attachment_id: record.id.clone(),
            origin: "uploaded".into(),
            kind: None,
            title: Some("In Use".into()),
            source_conversation_id: None,
            source_message_id: None,
            source_run_id: None,
        })
        .await
        .expect("register library asset");
    let key = object_key("local", &record.sha256);

    let response =
        crate::delete_attachment(state.clone(), axum::extract::Path(record.id.clone())).await;
    let (status, code) = h020_error_code(response).await;
    assert_eq!(
        (status, code.as_str()),
        (StatusCode::CONFLICT, "attachment_in_use")
    );
    assert!(
        bucket.get(&key).await.is_ok(),
        "an in-use refusal removed the bucket object"
    );
    assert!(
        state
            .auth
            .control
            .attachment_object("local", &record.sha256)
            .await
            .expect("read the object row")
            .is_some(),
        "an in-use refusal removed the attachment_objects row"
    );
    assert!(
        state
            .store
            .attachment_meta(record.id.clone())
            .await
            .expect("read the content row")
            .is_some(),
        "an in-use refusal removed the content row"
    );
}

#[tokio::test]
async fn blob_ops_attachment_upload_rollback_leaves_no_object_or_row() {
    let directory = tempfile::tempdir().expect("state directory");
    let bucket = h020_local_bucket_store(directory.path()).await;
    let store: Arc<dyn BlobStore> = bucket.clone();
    let (_state_dir, state) = h020_bucket_state(Some(store)).await;
    let connection = rusqlite::Connection::open(state.store.path()).expect("open content db");
    connection
        .execute_batch(
            "CREATE TRIGGER h020_fail_attachment_insert BEFORE INSERT ON attachments \
             BEGIN SELECT RAISE(ABORT, 'forced attachment insert failure'); END;",
        )
        .expect("install failure trigger");
    drop(connection);

    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        axum::http::header::CONTENT_TYPE,
        "text/plain".parse().unwrap(),
    );
    headers.insert("x-eggui-filename", "rollback.txt".parse().unwrap());
    let response = crate::upload_attachment(
        state.clone(),
        headers,
        bytes::Bytes::from_static(b"rollback bytes").into(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let sha256 = sha256_hex(b"rollback bytes");
    let key = object_key("local", &sha256);
    assert!(
        matches!(bucket.get(&key).await, Err(BlobError::NotFound(_))),
        "failed registration rollback left the bucket object behind"
    );
    assert!(
        state
            .auth
            .control
            .attachment_object("local", &sha256)
            .await
            .unwrap()
            .is_none(),
        "failed registration rollback left the attachment_objects row behind"
    );
}

#[tokio::test]
async fn blob_ops_attachment_report_discard_leaves_no_object_or_row() {
    let directory = tempfile::tempdir().expect("state directory");
    let bucket = h020_local_bucket_store(directory.path()).await;
    let store: Arc<dyn BlobStore> = bucket.clone();
    let (_state_dir, state) = h020_bucket_state(Some(store)).await;
    let stored = crate::store_report_attachments(
        &state,
        "Discard Report",
        0,
        b"%PDF-1.4\n%%EOF\n",
        "# Discard Report\n",
    )
    .await
    .expect("store report attachments");
    let pdf_sha = stored.pdf.sha256.clone();
    let markdown_sha = stored.markdown.as_ref().expect("markdown").sha256.clone();
    crate::discard_report_attachments(&state, &stored.records()).await;

    for sha in [pdf_sha, markdown_sha] {
        let key = object_key("local", &sha);
        assert!(
            matches!(bucket.get(&key).await, Err(BlobError::NotFound(_))),
            "report discard left object {sha} behind"
        );
        assert!(
            state
                .auth
                .control
                .attachment_object("local", &sha)
                .await
                .unwrap()
                .is_none(),
            "report discard left the attachment_objects row for {sha} behind"
        );
    }
}

#[tokio::test]
async fn blob_ops_attachment_library_purge_leaves_no_object_or_row() {
    let directory = tempfile::tempdir().expect("state directory");
    let bucket = h020_local_bucket_store(directory.path()).await;
    let store: Arc<dyn BlobStore> = bucket.clone();
    let (_state_dir, state) = h020_bucket_state(Some(store)).await;
    let record = h020_put_registered(&state, b"library purge bytes").await;
    let (asset, _) = state
        .store
        .register_library_asset(eggui_store::NewLibraryAsset {
            attachment_id: record.id.clone(),
            origin: "uploaded".into(),
            kind: None,
            title: Some("Purge Fixture".into()),
            source_conversation_id: None,
            source_message_id: None,
            source_run_id: None,
        })
        .await
        .expect("register library asset");
    state
        .store
        .trash_library_asset(asset.id.clone())
        .await
        .unwrap();
    let response =
        crate::library::purge_asset(state.clone(), axum::extract::Path(asset.id.clone())).await;
    assert_eq!(response.status(), StatusCode::OK);
    let key = object_key("local", &record.sha256);
    assert!(
        matches!(bucket.get(&key).await, Err(BlobError::NotFound(_))),
        "library purge left the bucket object behind"
    );
    assert!(
        state
            .auth
            .control
            .attachment_object("local", &record.sha256)
            .await
            .unwrap()
            .is_none(),
        "library purge left the attachment_objects row behind"
    );
}

#[tokio::test]
async fn blob_ops_attachment_gc_keeps_object_while_attachment_row_shares_hash() {
    let control_directory = tempfile::tempdir().expect("control directory");
    let control = control_store(&control_directory).await;
    let blob_directory = tempfile::tempdir().expect("blob store");
    let content_directory = tempfile::tempdir().expect("account content store");
    let store = LocalBlobStore::new(blob_directory.path());
    let account_id = "blob-ops-shared-gc";
    let now = eggui_control::now_ms();
    control
        .insert_account(&eggui_control::Account {
            id: account_id.to_owned(),
            username: "blob-ops-shared-gc@example.test".to_owned(),
            display_name: account_id.to_owned(),
            password_hash: "test-hash".to_owned(),
            role: "admin".to_owned(),
            role_id: "admin".to_owned(),
            state: "active".to_owned(),
            data_root: content_directory.path().to_string_lossy().into_owned(),
            disabled_at_ms: None,
            must_change_password: false,
            created_at_ms: now,
            updated_at_ms: now,
            last_login_at_ms: None,
        })
        .await
        .expect("create GC account");
    let content = eggui_store::Store::open(content_directory.path().join("eggui.sqlite3"))
        .await
        .expect("open content store");
    let bytes = b"shared gc attachment bytes";
    let hash = sha256_hex(bytes);
    let key = object_key(account_id, &hash);
    store.put(&key, bytes, &hash).await.expect("put object");
    record_object(&control, account_id, &hash, bytes.len(), "local").await;
    for id in ["gc-share-one", "gc-share-two"] {
        content
            .register_attachment(
                id.to_owned(),
                "shared.txt".to_owned(),
                "text/plain".to_owned(),
                bytes.len(),
                hash.clone(),
                "text".to_owned(),
            )
            .await
            .expect("register shared attachment");
    }
    let report = gc::delete_object(
        &store,
        &control,
        account_id,
        &hash,
        &crate::blob_ops::cache::BlobReadCache::default(),
    )
    .await
    .expect("gc report");
    assert!(
        report.skipped_referenced,
        "GC deleted an object still named by attachment rows: {report:?}"
    );
    assert!(!report.object_deleted);
    assert!(store.get(&key).await.is_ok());
    assert!(
        control
            .attachment_object(account_id, &hash)
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn blob_ops_attachment_cache_serves_second_read_without_bucket_call() {
    let directory = tempfile::tempdir().expect("state directory");
    let bucket_directory = directory.path().join("bucket");
    std::fs::create_dir_all(&bucket_directory).expect("bucket directory");
    let counting = Arc::new(CountingBlobStore::new(&bucket_directory));
    let store: Arc<dyn BlobStore> = counting.clone();
    let (_state_dir, state) = h020_bucket_state(Some(store)).await;
    let record = h020_put_registered(&state, b"cached bytes").await;

    let (_, first) = state.attachments.get(&record.id).await.expect("first read");
    let (_, second) = state
        .attachments
        .get(&record.id)
        .await
        .expect("second read");
    assert_eq!(first, b"cached bytes");
    assert_eq!(second, b"cached bytes");
    assert_eq!(
        counting.gets(),
        1,
        "the second read must be served from the read cache without a bucket call"
    );
}

#[tokio::test]
async fn blob_ops_attachment_unknown_backend_upload_fails_closed() {
    let directory = tempfile::tempdir().expect("state directory");
    let providers =
        eggui_integrations::ProviderManager::open(directory.path().join("providers.toml"))
            .await
            .expect("open providers");
    let store = eggui_store::Store::open(directory.path().join("eggui.sqlite3"))
        .await
        .expect("open content store");
    let mut state = crate::AppState::new("127.0.0.1:1", providers, store);
    let attachments_directory = directory.path().join("attachments");
    std::fs::create_dir_all(&attachments_directory).expect("attachment directory");
    state
        .auth
        .control
        .set_server_setting("attachment_backend/local", "bogus")
        .await
        .expect("set unknown backend");
    state.attachments = crate::blob_service::attachment_store(
        attachments_directory.clone(),
        "local",
        &state.store,
        state.auth.control.clone(),
    )
    .await;
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        axum::http::header::CONTENT_TYPE,
        "text/plain".parse().unwrap(),
    );
    headers.insert("x-eggui-filename", "closed.txt".parse().unwrap());
    let response = crate::upload_attachment(
        state.clone(),
        headers,
        bytes::Bytes::from_static(b"must not be local").into(),
    )
    .await;
    let (status, code) = h020_error_code(response).await;
    assert_eq!(
        (status, code.as_str()),
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "attachment_backend_unavailable"
        ),
        "an unknown backend must fail closed"
    );
    assert_eq!(
        h020_local_blob_files(&attachments_directory),
        0,
        "an unknown backend wrote bytes to the node's attachment directory"
    );
    let random = uuid::Uuid::new_v4().to_string();
    let read = crate::read_attachment(
        state.clone(),
        axum::extract::Path(random.clone()),
        axum::http::HeaderMap::new(),
    )
    .await;
    let (status, code) = h020_error_code(read).await;
    assert_eq!(
        (status, code.as_str()),
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "attachment_backend_unavailable"
        ),
        "a read on an unknown backend must fail closed"
    );
    let delete = crate::delete_attachment(state.clone(), axum::extract::Path(random)).await;
    let (status, code) = h020_error_code(delete).await;
    assert_eq!(
        (status, code.as_str()),
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "attachment_backend_unavailable"
        ),
        "a delete on an unknown backend must fail closed"
    );
    assert_eq!(
        h020_local_blob_files(&attachments_directory),
        0,
        "an unknown backend read/delete wrote bytes to the node's attachment directory"
    );
}

#[tokio::test]
async fn blob_ops_attachment_control_read_failure_upload_fails_closed() {
    let directory = tempfile::tempdir().expect("state directory");
    let providers =
        eggui_integrations::ProviderManager::open(directory.path().join("providers.toml"))
            .await
            .expect("open providers");
    let store = eggui_store::Store::open(directory.path().join("eggui.sqlite3"))
        .await
        .expect("open content store");
    let mut state = crate::AppState::new("127.0.0.1:1", providers, store);
    let attachments_directory = directory.path().join("attachments");
    std::fs::create_dir_all(&attachments_directory).expect("attachment directory");
    let control_path = directory.path().join("control.sqlite3");
    let connection = rusqlite::Connection::open(&control_path).expect("open control db");
    connection
        .execute_batch("DROP TABLE server_settings;")
        .expect("make the control backend setting unreadable");
    drop(connection);
    state.attachments = crate::blob_service::attachment_store(
        attachments_directory.clone(),
        "local",
        &state.store,
        state.auth.control.clone(),
    )
    .await;
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        axum::http::header::CONTENT_TYPE,
        "text/plain".parse().unwrap(),
    );
    headers.insert("x-eggui-filename", "outage.txt".parse().unwrap());
    let response = crate::upload_attachment(
        state.clone(),
        headers,
        bytes::Bytes::from_static(b"must not be local").into(),
    )
    .await;
    let (status, code) = h020_error_code(response).await;
    assert_eq!(
        (status, code.as_str()),
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "attachment_backend_unavailable"
        ),
        "a control read failure must fail closed"
    );
    assert_eq!(
        h020_local_blob_files(&attachments_directory),
        0,
        "a control read failure wrote bytes to the node's attachment directory"
    );
    let random = uuid::Uuid::new_v4().to_string();
    let read = crate::read_attachment(
        state.clone(),
        axum::extract::Path(random.clone()),
        axum::http::HeaderMap::new(),
    )
    .await;
    let (status, code) = h020_error_code(read).await;
    assert_eq!(
        (status, code.as_str()),
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "attachment_backend_unavailable"
        ),
        "a read during a control read failure must fail closed"
    );
    let delete = crate::delete_attachment(state.clone(), axum::extract::Path(random)).await;
    let (status, code) = h020_error_code(delete).await;
    assert_eq!(
        (status, code.as_str()),
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "attachment_backend_unavailable"
        ),
        "a delete during a control read failure must fail closed"
    );
    assert_eq!(
        h020_local_blob_files(&attachments_directory),
        0,
        "a control read failure read/delete wrote bytes to the node's attachment directory"
    );
}

#[tokio::test]
async fn blob_ops_attachment_s3_unavailable_gate() {
    let (_state_dir, state) = h020_bucket_state(None).await;
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        axum::http::header::CONTENT_TYPE,
        "text/plain".parse().unwrap(),
    );
    headers.insert("x-eggui-filename", "unavailable.txt".parse().unwrap());
    let response = crate::upload_attachment(
        state.clone(),
        headers,
        bytes::Bytes::from_static(b"unavailable bucket").into(),
    )
    .await;
    let (status, code) = h020_error_code(response).await;
    assert_eq!(
        (status, code.as_str()),
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "attachment_backend_unavailable"
        )
    );
    let read = crate::read_attachment(
        state.clone(),
        axum::extract::Path(uuid::Uuid::new_v4().to_string()),
        axum::http::HeaderMap::new(),
    )
    .await;
    let (status, code) = h020_error_code(read).await;
    assert_eq!(
        (status, code.as_str()),
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "attachment_backend_unavailable"
        ),
        "read on an unreachable bucket must report 503"
    );
    let delete = crate::delete_attachment(
        state.clone(),
        axum::extract::Path(uuid::Uuid::new_v4().to_string()),
    )
    .await;
    let (status, code) = h020_error_code(delete).await;
    assert_eq!(
        (status, code.as_str()),
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "attachment_backend_unavailable"
        ),
        "delete on an unreachable bucket must report 503"
    );
}
struct DeleteFailureStore {
    inner: LocalBlobStore,
}

#[async_trait]
impl BlobStore for DeleteFailureStore {
    async fn put(&self, key: &str, bytes: &[u8], sha256: &str) -> Result<ObjectStat, BlobError> {
        self.inner.put(key, bytes, sha256).await
    }

    async fn put_file(
        &self,
        key: &str,
        path: &Path,
        sha256: &str,
        len: u64,
    ) -> Result<ObjectStat, BlobError> {
        self.inner.put_file(key, path, sha256, len).await
    }

    async fn get(&self, key: &str) -> Result<Vec<u8>, BlobError> {
        self.inner.get(key).await
    }

    async fn get_verified(&self, key: &str) -> Result<Vec<u8>, BlobError> {
        self.inner.get_verified(key).await
    }

    async fn get_range(
        &self,
        key: &str,
        range: crate::blob::ByteRange,
    ) -> Result<Vec<u8>, BlobError> {
        self.inner.get_range(key, range).await
    }

    async fn delete(&self, _key: &str) -> Result<bool, BlobError> {
        Err(BlobError::Backend("injected delete failure".to_owned()))
    }

    async fn stat(&self, key: &str) -> Result<ObjectStat, BlobError> {
        self.inner.stat(key).await
    }

    async fn list_prefix(&self, prefix: &str) -> Result<Vec<ObjectStat>, BlobError> {
        self.inner.list_prefix(prefix).await
    }
}

#[tokio::test]
async fn blob_ops_attachment_delete_failure_keeps_catalogue_row_and_reports_500() {
    let directory = tempfile::tempdir().expect("state directory");
    let bucket_directory = directory.path().join("bucket");
    std::fs::create_dir_all(&bucket_directory).expect("bucket directory");
    let failing = Arc::new(DeleteFailureStore {
        inner: LocalBlobStore::new(&bucket_directory),
    });
    let store: Arc<dyn BlobStore> = failing.clone();
    let (_state_dir, state) = h020_bucket_state(Some(store)).await;
    let record = h020_put_registered(&state, b"delete failure bytes").await;

    let response =
        crate::delete_attachment(state.clone(), axum::extract::Path(record.id.clone())).await;
    let (status, _) = h020_error_code(response).await;
    assert_eq!(
        status,
        StatusCode::INTERNAL_SERVER_ERROR,
        "a failed object delete must report 500 rather than 204"
    );
    assert!(
        state
            .auth
            .control
            .attachment_object("local", &record.sha256)
            .await
            .expect("read the object row")
            .is_some(),
        "a failed object delete must keep the attachment_objects row for doctor/GC retry"
    );
    assert!(
        failing
            .inner
            .get(&object_key("local", &record.sha256))
            .await
            .is_ok(),
        "the failed object must still be present for retry"
    );
}

#[tokio::test]
async fn blob_ops_attachment_cache_evicts_and_reloads_under_budget() {
    let directory = tempfile::tempdir().expect("state directory");
    let bucket_directory = directory.path().join("bucket");
    std::fs::create_dir_all(&bucket_directory).expect("bucket directory");
    let counting = Arc::new(CountingBlobStore::new(&bucket_directory));
    let store: Arc<dyn BlobStore> = counting.clone();
    let cache = Arc::new(crate::blob_ops::cache::BlobReadCache::new(6));
    let (_state_dir, state) = h020_bucket_state_with_cache(Some(store), cache).await;
    let first = h020_put_registered(&state, b"aaa").await;
    let second = h020_put_registered(&state, b"bbbb").await;

    assert_eq!(
        state.attachments.get(&first.id).await.expect("read A").1,
        b"aaa"
    );
    assert_eq!(
        state.attachments.get(&second.id).await.expect("read B").1,
        b"bbbb"
    );
    assert_eq!(counting.gets(), 2, "each miss reads the bucket once");

    // The 6-byte budget cannot hold 3 + 4 bytes, so reading B evicted A and
    // the next read of A must reload from the bucket.
    assert_eq!(
        state.attachments.get(&first.id).await.expect("reload A").1,
        b"aaa"
    );
    assert_eq!(
        counting.gets(),
        3,
        "an evicted cache entry must be reloaded from the bucket"
    );
    let (budget, used) = state
        .attachments
        .blob_backend()
        .expect("backend")
        .cache
        .cache_bytes()
        .await;
    assert_eq!(
        (budget, used),
        (6, 3),
        "the cache must respect its byte budget"
    );
}

#[tokio::test]
async fn blob_ops_attachment_cache_drops_corrupted_entry_and_refetches() {
    let directory = tempfile::tempdir().expect("state directory");
    let bucket_directory = directory.path().join("bucket");
    std::fs::create_dir_all(&bucket_directory).expect("bucket directory");
    let counting = Arc::new(CountingBlobStore::new(&bucket_directory));
    let store: Arc<dyn BlobStore> = counting.clone();
    let (_state_dir, state) = h020_bucket_state(Some(store)).await;
    let record = h020_put_registered(&state, b"cached bytes").await;

    let (_, first) = state.attachments.get(&record.id).await.expect("first read");
    assert_eq!(first, b"cached bytes");
    assert_eq!(counting.gets(), 1);

    let cache = state
        .attachments
        .blob_backend()
        .expect("backend")
        .cache
        .clone();
    assert!(
        cache
            .overwrite_for_test(
                "local",
                &record.sha256,
                bytes::Bytes::from_static(b"corrupted entry")
            )
            .await,
        "the cache entry exists before corruption"
    );
    let (_, second) = state
        .attachments
        .get(&record.id)
        .await
        .expect("second read");
    assert_eq!(second, b"cached bytes");
    assert_eq!(
        counting.gets(),
        2,
        "a corrupted cache entry must be dropped and re-fetched"
    );
}

#[tokio::test]
async fn blob_ops_attachment_cache_never_stores_hash_mismatch() {
    let directory = tempfile::tempdir().expect("state directory");
    let bucket_directory = directory.path().join("bucket");
    std::fs::create_dir_all(&bucket_directory).expect("bucket directory");
    let counting = Arc::new(CountingBlobStore::new(&bucket_directory));
    let store: Arc<dyn BlobStore> = counting.clone();
    let (_state_dir, state) = h020_bucket_state(Some(store)).await;
    let record = h020_put_registered(&state, b"good bytes").await;
    let key = object_key("local", &record.sha256);
    let object_path = bucket_directory.join(&key);
    std::fs::write(&object_path, b"bad bytes").expect("tamper the bucket object");

    let error = state
        .attachments
        .get_checked(&record.id)
        .await
        .expect_err("a mismatched object must be refused");
    assert_eq!(error.code, "attachment_hash_mismatch");
    assert_eq!(counting.gets(), 1);
    let cache = state
        .attachments
        .blob_backend()
        .expect("backend")
        .cache
        .clone();
    assert!(
        cache.get("local", &record.sha256).await.is_none(),
        "a hash mismatch must never be cached"
    );
    assert_eq!(
        cache.cache_bytes().await.1,
        0,
        "a hash mismatch must leave the cache empty"
    );

    // Repairing the object lets a later read fetch and verify it.
    std::fs::write(&object_path, b"good bytes").expect("repair the bucket object");
    let (_, bytes) = state
        .attachments
        .get(&record.id)
        .await
        .expect("read after repair");
    assert_eq!(bytes, b"good bytes");
    assert_eq!(counting.gets(), 2);
}

// ---------------------------------------------------------------------------
// Corrective gates: canonical barrier root, staged sync, guard, cache.
// ---------------------------------------------------------------------------

async fn h033_hosted_state(
    cache: Arc<crate::blob_ops::cache::BlobReadCache>,
) -> (
    tempfile::TempDir,
    crate::AppState,
    Arc<crate::accounts::AccountRegistry>,
) {
    let directory = tempfile::tempdir().expect("hosted state directory");
    let base = directory.path().to_path_buf();
    let control = Arc::new(
        ControlStore::open_sync(base.join("control.sqlite3")).expect("open hosted control"),
    );
    let account_id = "tenant-a";
    let now = eggui_control::now_ms();
    control
        .insert_account(&eggui_control::Account {
            id: account_id.to_owned(),
            username: "tenant-a@example.test".to_owned(),
            display_name: account_id.to_owned(),
            password_hash: "test-hash".to_owned(),
            role: "admin".to_owned(),
            role_id: "admin".to_owned(),
            state: "active".to_owned(),
            data_root: base
                .join("accounts")
                .join(account_id)
                .to_string_lossy()
                .into_owned(),
            disabled_at_ms: None,
            must_change_password: false,
            created_at_ms: now,
            updated_at_ms: now,
            last_login_at_ms: None,
        })
        .await
        .expect("insert hosted account");
    let registry = Arc::new(crate::accounts::AccountRegistry::new_with_limit_and_cache(
        control.clone(),
        base,
        4,
        cache,
    ));
    let runtime = registry
        .runtime(account_id)
        .await
        .expect("open hosted runtime");
    let mut state = crate::AppState::with_control(
        "127.0.0.1:1",
        runtime.providers.clone(),
        runtime.store.clone(),
        control,
    );
    state.account_id = account_id.to_owned();
    state.attachments = runtime.attachments.clone();
    state.auth.accounts = Some(registry.clone());
    (directory, state, registry)
}

fn h033_staged_upload(
    directory: &Path,
    bytes: &[u8],
) -> (crate::upload_staging::StagedUpload, crate::AttachmentRecord) {
    let path = directory.join(format!("staged-{}.bin", uuid::Uuid::new_v4()));
    std::fs::write(&path, bytes).expect("write staged bytes");
    let sha256 = sha256_hex(bytes);
    let staged = crate::upload_staging::StagedUpload::for_test(path, bytes.len(), sha256.clone())
        .expect("wrap staged upload");
    let record = crate::AttachmentRecord {
        id: uuid::Uuid::new_v4().to_string(),
        name: "staged.txt".to_owned(),
        media_type: "text/plain".to_owned(),
        bytes: bytes.len(),
        sha256,
        kind: Some(crate::StoredKind::Text),
    };
    (staged, record)
}

#[tokio::test]
async fn h033_barrier_root_is_node_wide_for_hosted_and_single_owner() {
    let cache = Arc::new(crate::blob_ops::cache::BlobReadCache::default());
    let (_directory, state, registry) = h033_hosted_state(cache).await;
    let base = registry.data_dir().to_path_buf();
    let account_root = state
        .store
        .path()
        .parent()
        .expect("account content root")
        .to_path_buf();
    assert_eq!(state.attachment_barrier_root(), base);
    assert_eq!(account_root, base.join("accounts").join("tenant-a"));
    assert_ne!(
        state.attachment_barrier_root(),
        account_root,
        "the hosted barrier must not be the per-account content root"
    );

    let single = tempfile::tempdir().expect("single owner directory");
    let root = single.path().join("data");
    let store = eggui_store::Store::open(root.join("eggui.sqlite3"))
        .await
        .expect("open single owner store");
    assert_eq!(
        crate::local_ops::attachment_barrier_root(None, &store),
        root,
        "the single-owner barrier stays the data directory"
    );
}

#[tokio::test]
async fn h033_persist_staged_syncs_object_and_metadata_before_rename() {
    let directory = tempfile::tempdir().expect("publication directory");
    let attachments = directory.path().join("attachments");
    let store = crate::AttachmentStore::new(attachments.clone());
    let bytes = b"durable staged publish bytes";
    let (staged, record) = h033_staged_upload(directory.path(), bytes);
    let object = attachments.join(format!("{}.blob", record.id));
    let metadata = attachments.join(format!("{}.json", record.id));
    let events = Arc::new(std::sync::Mutex::new(Vec::<(String, bool, bool)>::new()));
    let hook_events = events.clone();
    let hook_object = object.clone();
    let hook_metadata = metadata.clone();
    let hooked = store
        .clone()
        .with_staged_sync_hook(Arc::new(move |path, stage| {
            let _ = path;
            hook_events.lock().expect("events lock").push((
                stage.to_owned(),
                hook_object.exists(),
                hook_metadata.exists(),
            ));
            Ok(())
        }));
    hooked
        .persist_staged(&record, &staged)
        .await
        .expect("staged publication succeeds");
    let recorded = events.lock().expect("events lock").clone();
    let stages = recorded
        .iter()
        .map(|event| event.0.as_str())
        .collect::<Vec<_>>();
    assert_eq!(stages, vec!["object", "metadata"]);
    assert!(
        !recorded[0].1 && !recorded[0].2,
        "the object sync must run before either rename"
    );
    assert!(
        !recorded[1].2,
        "the metadata sync must run before the metadata rename"
    );
    assert!(object.is_file());
    assert!(metadata.is_file());
    assert_eq!(std::fs::read(&object).expect("read object"), bytes);
}

#[tokio::test]
async fn h033_sync_failure_prevents_upload_publication_and_rows() {
    let directory = tempfile::tempdir().expect("publication directory");
    let providers =
        eggui_integrations::ProviderManager::open(directory.path().join("providers.toml"))
            .await
            .expect("open providers");
    let store = eggui_store::Store::open(directory.path().join("eggui.sqlite3"))
        .await
        .expect("open content store");
    let mut state = crate::AppState::new("127.0.0.1:1", providers, store);
    let bytes = b"injected staged sync failure";
    let sha256 = sha256_hex(bytes);
    state.attachments = state
        .attachments
        .clone()
        .with_staged_sync_hook(Arc::new(|_, stage| {
            if stage == "metadata" {
                Err(std::io::Error::other("injected metadata sync failure"))
            } else {
                Ok(())
            }
        }));
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        "x-eggui-filename",
        axum::http::HeaderValue::from_static("fail.txt"),
    );
    headers.insert(
        "content-type",
        axum::http::HeaderValue::from_static("text/plain"),
    );
    let response = crate::upload_attachment(
        state.clone(),
        headers,
        axum::body::Body::from(bytes.to_vec()),
    )
    .await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        state.store.attachment_count_by_sha(sha256).await.unwrap(),
        0,
        "a sync failure must not write a content row"
    );
    let attachments = directory.path().join("attachments");
    if let Ok(entries) = std::fs::read_dir(&attachments) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            assert!(
                !name.ends_with(".blob") && !name.ends_with(".json") && !name.contains(".tmp"),
                "a failed publication left {name} behind"
            );
        }
    }
}

#[tokio::test]
async fn h033_hosted_upload_and_delete_of_same_sha_serialize_on_canonical_barrier() {
    let cache = Arc::new(crate::blob_ops::cache::BlobReadCache::default());
    let (_directory, state, _registry) = h033_hosted_state(cache).await;
    let bytes = b"hosted same sha race bytes";
    let record = h020_put_registered(&state, bytes).await;
    let root = state.attachment_barrier_root();
    let held = crate::local_ops::lock_attachments(&root, false).expect("hold canonical barrier");
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        "x-eggui-filename",
        axum::http::HeaderValue::from_static("race.txt"),
    );
    headers.insert(
        "content-type",
        axum::http::HeaderValue::from_static("text/plain"),
    );
    let upload_state = state.clone();
    let upload = tokio::spawn(async move {
        crate::upload_attachment(
            upload_state,
            headers,
            axum::body::Body::from(bytes.to_vec()),
        )
        .await
    });
    let delete_state = state.clone();
    let id = record.id.clone();
    let delete = tokio::spawn(async move {
        crate::delete_attachment(delete_state, axum::extract::Path(id)).await
    });
    tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    assert!(
        !upload.is_finished(),
        "upload publication must wait for the canonical barrier"
    );
    assert!(
        !delete.is_finished(),
        "delete must wait for the canonical barrier"
    );
    drop(held);
    let upload_response = upload.await.expect("upload task joins");
    let delete_response = delete.await.expect("delete task joins");
    assert_eq!(upload_response.status(), StatusCode::CREATED);
    assert_eq!(delete_response.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        state
            .store
            .attachment_count_by_sha(record.sha256.clone())
            .await
            .unwrap(),
        1,
        "same-SHA upload and delete must leave one valid content row"
    );
    assert!(
        state
            .store
            .attachment_meta(record.id.clone())
            .await
            .unwrap()
            .is_none(),
        "the deleted attachment row must be gone"
    );
    assert_eq!(
        h020_local_blob_files(&state.attachments.directory),
        1,
        "the surviving content row must keep exactly one local object"
    );
}

async fn h033_insert_local_account(control: &ControlStore, data_root: &Path) {
    let now = eggui_control::now_ms();
    control
        .insert_account(&eggui_control::Account {
            id: "local".to_owned(),
            username: "local@example.test".to_owned(),
            display_name: "local".to_owned(),
            password_hash: "test-hash".to_owned(),
            role: "admin".to_owned(),
            role_id: "admin".to_owned(),
            state: "active".to_owned(),
            data_root: data_root.to_string_lossy().into_owned(),
            disabled_at_ms: None,
            must_change_password: false,
            created_at_ms: now,
            updated_at_ms: now,
            last_login_at_ms: None,
        })
        .await
        .expect("insert local control account");
}

async fn h033_wait_until_clean(
    state: &crate::AppState,
    bucket: &dyn BlobStore,
    key: &str,
    sha256: &str,
) {
    for _ in 0..600 {
        let object_gone = bucket.get(key).await.is_err();
        let row_gone = state
            .auth
            .control
            .attachment_object("local", sha256)
            .await
            .unwrap()
            .is_none();
        if object_gone && row_gone {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn h033_cancelled_upload_cleans_unregistered_object_and_control_row() {
    let directory = tempfile::tempdir().expect("state directory");
    let bucket = h020_local_bucket_store(directory.path()).await;
    let store: Arc<dyn BlobStore> = bucket.clone();
    let cache = Arc::new(crate::blob_ops::cache::BlobReadCache::default());
    let (_state_directory, state) = h020_bucket_state_with_cache(Some(store), cache).await;
    let bytes = b"cancelled publication bytes";
    let hash = sha256_hex(bytes);
    let key = object_key("local", &hash);
    let root = state.attachment_barrier_root();
    let held = crate::local_ops::lock_attachments(&root, false).expect("hold canonical barrier");
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        "x-eggui-filename",
        axum::http::HeaderValue::from_static("cancel.txt"),
    );
    headers.insert(
        "content-type",
        axum::http::HeaderValue::from_static("text/plain"),
    );
    let upload_state = state.clone();
    let upload = tokio::spawn(async move {
        crate::upload_attachment(
            upload_state,
            headers,
            axum::body::Body::from(bytes.to_vec()),
        )
        .await
    });
    let mut written = false;
    for _ in 0..200 {
        if bucket.get(&key).await.is_ok() {
            written = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert!(written, "the object is written before the barrier");
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    upload.abort();
    let _ = upload.await;
    drop(held);
    h033_wait_until_clean(&state, bucket.as_ref(), &key, &hash).await;
    assert!(
        matches!(bucket.get(&key).await, Err(BlobError::NotFound(_))),
        "a cancelled upload left an un-catalogued bucket object"
    );
    assert!(
        state
            .auth
            .control
            .attachment_object("local", &hash)
            .await
            .unwrap()
            .is_none(),
        "a cancelled upload left an attachment_objects row"
    );
    assert_eq!(state.store.attachment_count_by_sha(hash).await.unwrap(), 0);
}

/// Live gate: a cancelled upload against the local MinIO endpoint removes
/// the object and its control row through the drop-spawned publication cleanup.
#[tokio::test]
async fn h033_live_minio_cancelled_upload_cleans_unregistered_object() {
    let Some(bucket) = live_bucket_store() else {
        println!("skipped live MinIO H033 cancellation gate: EGGUI_TEST_S3 is unset");
        return;
    };
    let store: Arc<dyn BlobStore> = bucket.clone();
    let cache = Arc::new(crate::blob_ops::cache::BlobReadCache::default());
    let (_state_directory, state) = h020_bucket_state_with_cache(Some(store), cache).await;
    let bytes = format!("live cancelled publication {}", uuid::Uuid::new_v4()).into_bytes();
    let hash = sha256_hex(&bytes);
    let key = object_key("local", &hash);
    let root = state.attachment_barrier_root();
    let held = crate::local_ops::lock_attachments(&root, false).expect("hold canonical barrier");
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        "x-eggui-filename",
        axum::http::HeaderValue::from_static("cancel.txt"),
    );
    headers.insert(
        "content-type",
        axum::http::HeaderValue::from_static("text/plain"),
    );
    let upload_state = state.clone();
    let upload = tokio::spawn(async move {
        crate::upload_attachment(upload_state, headers, axum::body::Body::from(bytes)).await
    });
    let mut written = false;
    for _ in 0..600 {
        if bucket.get(&key).await.is_ok() {
            written = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert!(
        written,
        "the object is written to the live bucket before the canonical barrier"
    );
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    upload.abort();
    let _ = upload.await;
    drop(held);
    h033_wait_until_clean(&state, bucket.as_ref(), &key, &hash).await;
    assert!(
        matches!(bucket.get(&key).await, Err(BlobError::NotFound(_))),
        "a cancelled upload left an un-catalogued object in the live bucket"
    );
    assert!(
        state
            .auth
            .control
            .attachment_object("local", &hash)
            .await
            .unwrap()
            .is_none(),
        "a cancelled upload left an attachment_objects row"
    );
    assert_eq!(state.store.attachment_count_by_sha(hash).await.unwrap(), 0);
}

#[tokio::test]
async fn h033_explicit_cleanup_removes_unregistered_object_row_and_cache() {
    let directory = tempfile::tempdir().expect("state directory");
    let bucket = h020_local_bucket_store(directory.path()).await;
    let store: Arc<dyn BlobStore> = bucket.clone();
    let cache = Arc::new(crate::blob_ops::cache::BlobReadCache::default());
    let (_state_directory, state) = h020_bucket_state_with_cache(Some(store), cache.clone()).await;
    let bytes = b"explicit cleanup bytes";
    let hash = sha256_hex(bytes);
    let key = object_key("local", &hash);
    let staged_path = directory.path().join("staged-cleanup.txt");
    std::fs::write(&staged_path, bytes).expect("write staged bytes");
    let staged =
        crate::upload_staging::StagedUpload::for_test(staged_path, bytes.len(), hash.clone())
            .expect("wrap staged upload");
    let (record, pending) = state
        .attachments
        .prepare_staged("cleanup.txt".into(), "text/plain".into(), &staged)
        .await
        .expect("prepare staged publication");
    assert!(bucket.get(&key).await.is_ok());
    assert!(
        state
            .attachments
            .blob_backend()
            .expect("bucket backend")
            .pending
            .is_pending("local", &hash),
        "the staged object stays pending until publication is cleaned up"
    );
    assert!(
        cache
            .put("local", &hash, bytes::Bytes::from_static(bytes))
            .await
    );
    let guard = crate::PublicationGuard::arm(
        state.attachments.clone(),
        record.clone(),
        state.attachment_barrier_root(),
        pending,
    );
    guard.cleanup().await;
    assert!(
        !state
            .attachments
            .blob_backend()
            .expect("bucket backend")
            .pending
            .is_pending("local", &hash),
        "cleanup releases the pending mark"
    );
    assert!(matches!(
        bucket.get(&key).await,
        Err(BlobError::NotFound(_))
    ));
    assert!(
        state
            .auth
            .control
            .attachment_object("local", &hash)
            .await
            .unwrap()
            .is_none()
    );
    assert!(cache.get("local", &hash).await.is_none());
}

#[tokio::test]
async fn h033_cleanup_preserves_bytes_registered_by_another_upload() {
    let directory = tempfile::tempdir().expect("state directory");
    let bucket = h020_local_bucket_store(directory.path()).await;
    let store: Arc<dyn BlobStore> = bucket.clone();
    let (_state_directory, state) = h020_bucket_state(Some(store)).await;
    let bytes = b"shared publication bytes";
    let hash = sha256_hex(bytes);
    let key = object_key("local", &hash);
    let staged_path = directory.path().join("staged-shared.txt");
    std::fs::write(&staged_path, bytes).expect("write staged bytes");
    let staged =
        crate::upload_staging::StagedUpload::for_test(staged_path, bytes.len(), hash.clone())
            .expect("wrap staged upload");
    let (record, pending) = state
        .attachments
        .prepare_staged("shared.txt".into(), "text/plain".into(), &staged)
        .await
        .expect("prepare staged publication");
    state
        .attachments
        .publish_staged(&record, &staged)
        .await
        .expect("publish staged catalogue row");
    assert!(
        state
            .attachments
            .blob_backend()
            .expect("bucket backend")
            .pending
            .is_pending("local", &hash),
        "publishing the catalogue row keeps the mark until cleanup disarms"
    );
    let guard = crate::PublicationGuard::arm(
        state.attachments.clone(),
        record.clone(),
        state.attachment_barrier_root(),
        pending,
    );
    let other_id = uuid::Uuid::new_v4().to_string();
    state
        .store
        .register_attachment(
            other_id,
            "other.txt".into(),
            "text/plain".into(),
            bytes.len(),
            hash.clone(),
            "text".into(),
        )
        .await
        .expect("concurrent same-SHA registration");
    guard.cleanup().await;
    assert!(
        bucket.get(&key).await.is_ok(),
        "cleanup removed bytes another content row references"
    );
    assert!(
        state
            .auth
            .control
            .attachment_object("local", &hash)
            .await
            .unwrap()
            .is_some(),
        "cleanup removed the catalogue row of a referenced object"
    );
    assert_eq!(state.store.attachment_count_by_sha(hash).await.unwrap(), 1);
}

#[tokio::test]
async fn h033_gc_delete_invalidates_shared_cache() {
    let directory = tempfile::tempdir().expect("state directory");
    let bucket = h020_local_bucket_store(directory.path()).await;
    let store: Arc<dyn BlobStore> = bucket.clone();
    let cache = Arc::new(crate::blob_ops::cache::BlobReadCache::default());
    let (state_directory, state) =
        h020_bucket_state_with_cache(Some(store.clone()), cache.clone()).await;
    h033_insert_local_account(&state.auth.control, state_directory.path()).await;
    let bytes = b"gc cache invalidation bytes";
    let hash = sha256_hex(bytes);
    let key = object_key("local", &hash);
    bucket.put(&key, bytes, &hash).await.expect("put object");
    record_object(&state.auth.control, "local", &hash, bytes.len(), "local").await;
    assert!(
        cache
            .put("local", &hash, bytes::Bytes::from_static(bytes))
            .await
    );
    let report = gc::delete_object(
        store.as_ref(),
        &state.auth.control,
        "local",
        &hash,
        cache.as_ref(),
    )
    .await
    .expect("gc delete report");
    assert!(report.object_deleted && report.row_deleted);
    assert!(
        cache.get("local", &hash).await.is_none(),
        "GC delete left a stale shared cache entry"
    );
}

#[tokio::test]
async fn h033_sweep_invalidates_shared_cache() {
    let directory = tempfile::tempdir().expect("state directory");
    let bucket = h020_local_bucket_store(directory.path()).await;
    let store: Arc<dyn BlobStore> = bucket.clone();
    let cache = Arc::new(crate::blob_ops::cache::BlobReadCache::default());
    let (state_directory, state) = h020_bucket_state_with_cache(Some(store), cache.clone()).await;
    h033_insert_local_account(&state.auth.control, state_directory.path()).await;
    let bytes = b"sweep cache invalidation bytes";
    let hash = sha256_hex(bytes);
    let key = object_key("local", &hash);
    bucket.put(&key, bytes, &hash).await.expect("put object");
    state
        .auth
        .control
        .record_attachment_object(&AttachmentObject {
            account_id: "local".to_owned(),
            sha256: hash.clone(),
            bytes: bytes.len() as i64,
            backend: "local".to_owned(),
            created_at_ms: eggui_control::now_ms() - crate::ATTACHMENT_GC_TTL_MS - 1_000,
        })
        .await
        .expect("record stale object");
    assert!(
        cache
            .put("local", &hash, bytes::Bytes::from_static(bytes))
            .await
    );
    let response = crate::attachment_gc(state.clone()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(matches!(
        bucket.get(&key).await,
        Err(BlobError::NotFound(_))
    ));
    assert!(
        cache.get("local", &hash).await.is_none(),
        "sweep left a stale shared cache entry"
    );
    assert!(
        state
            .auth
            .control
            .attachment_object("local", &hash)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn blob_ops_migration_missing_legacy_records_refuses_without_flipping() {
    let control_directory = tempfile::tempdir().expect("control directory");
    let control = control_store(&control_directory).await;
    let source_directory = tempfile::tempdir().expect("source attachments");
    let target_directory = tempfile::tempdir().expect("target blobs");
    let source = source_directory.path().join("attachments");
    let target = LocalBlobStore::new(target_directory.path());
    let account_id = "blob-ops-missing-legacy";
    control
        .set_server_setting("attachment_backend/blob-ops-missing-legacy", "local")
        .await
        .expect("select local backend");

    let error = migrate::migrate_account(&control, account_id, &source, &target, "s3")
        .await
        .expect_err("a missing legacy directory must refuse migration");
    assert!(error.contains("does not exist"), "{error}");
    assert_eq!(
        control
            .server_setting("attachment_backend/blob-ops-missing-legacy")
            .await
            .unwrap()
            .as_deref(),
        Some("local"),
        "a failed migration must leave the backend local"
    );
    assert!(
        control
            .list_attachment_objects(account_id)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        target
            .list_prefix(&format!("accounts/{account_id}/attachments/"))
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn blob_ops_migration_empty_legacy_directory_refuses_without_flipping() {
    let control_directory = tempfile::tempdir().expect("control directory");
    let control = control_store(&control_directory).await;
    let source_directory = tempfile::tempdir().expect("source attachments");
    let target_directory = tempfile::tempdir().expect("target blobs");
    let source = source_directory.path().join("attachments");
    tokio::fs::create_dir_all(&source)
        .await
        .expect("create empty legacy directory");
    let target = LocalBlobStore::new(target_directory.path());
    let account_id = "blob-ops-empty-legacy";
    control
        .set_server_setting("attachment_backend/blob-ops-empty-legacy", "local")
        .await
        .expect("select local backend");

    let error = migrate::migrate_account(&control, account_id, &source, &target, "s3")
        .await
        .expect_err("an empty legacy directory must not flip the backend");
    assert!(error.contains("no legacy attachment records"), "{error}");
    assert_eq!(
        control
            .server_setting("attachment_backend/blob-ops-empty-legacy")
            .await
            .unwrap()
            .as_deref(),
        Some("local")
    );
}

#[tokio::test]
async fn h033_gc_skips_a_pending_publication_and_collects_it_later() {
    let directory = tempfile::tempdir().expect("state directory");
    let bucket = h020_local_bucket_store(directory.path()).await;
    let store: Arc<dyn BlobStore> = bucket.clone();
    let (state_directory, state) = h020_bucket_state_with_cache(
        Some(store),
        Arc::new(crate::blob_ops::cache::BlobReadCache::default()),
    )
    .await;
    h033_insert_local_account(&state.auth.control, state_directory.path()).await;
    let backend = state
        .attachments
        .blob_backend()
        .expect("bucket backend")
        .clone();
    let bytes = b"pending publication bytes";
    let hash = sha256_hex(bytes);
    let key = object_key("local", &hash);
    bucket.put(&key, bytes, &hash).await.expect("put object");
    state
        .auth
        .control
        .record_attachment_object(&AttachmentObject {
            account_id: "local".to_owned(),
            sha256: hash.clone(),
            bytes: bytes.len() as i64,
            backend: "local".to_owned(),
            created_at_ms: eggui_control::now_ms() - crate::ATTACHMENT_GC_TTL_MS - 1_000,
        })
        .await
        .expect("record stale object");

    let pending = backend.pending.mark("local", &hash).await;
    let response = crate::attachment_gc(state.clone()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        bucket.get(&key).await.is_ok(),
        "GC deleted an object with an in-flight publication"
    );
    assert!(
        state
            .auth
            .control
            .attachment_object("local", &hash)
            .await
            .unwrap()
            .is_some(),
        "GC deleted the row of an in-flight publication"
    );

    // A young catalogue row is kept by the 24h TTL even when not pending.
    drop(pending);
    let young = b"young publication bytes";
    let young_hash = sha256_hex(young);
    let young_key = object_key("local", &young_hash);
    bucket
        .put(&young_key, young, &young_hash)
        .await
        .expect("put young object");
    state
        .auth
        .control
        .record_attachment_object(&AttachmentObject {
            account_id: "local".to_owned(),
            sha256: young_hash.clone(),
            bytes: young.len() as i64,
            backend: "local".to_owned(),
            created_at_ms: eggui_control::now_ms(),
        })
        .await
        .expect("record young object");
    let response = crate::attachment_gc(state.clone()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        bucket.get(&young_key).await.is_ok(),
        "GC collected an object inside the 24h TTL"
    );
    assert!(
        state
            .auth
            .control
            .attachment_object("local", &young_hash)
            .await
            .unwrap()
            .is_some()
    );

    // Once the mark is cleared the stale object is collected normally.
    let response = crate::attachment_gc(state.clone()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        matches!(bucket.get(&key).await, Err(BlobError::NotFound(_))),
        "a completed publication was not collected after its TTL"
    );
    assert!(
        state
            .auth
            .control
            .attachment_object("local", &hash)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn h033_gc_waits_for_a_pending_mark_after_its_snapshot() {
    let directory = tempfile::tempdir().expect("state directory");
    let bucket = h020_local_bucket_store(directory.path()).await;
    let store: Arc<dyn BlobStore> = bucket.clone();
    let (state_directory, state) = h020_bucket_state(Some(store)).await;
    h033_insert_local_account(&state.auth.control, state_directory.path()).await;
    let backend = state
        .attachments
        .blob_backend()
        .expect("bucket backend")
        .clone();
    let bytes = b"gated pending publication bytes";
    let hash = sha256_hex(bytes);
    let key = object_key("local", &hash);
    bucket.put(&key, bytes, &hash).await.expect("put object");
    state
        .auth
        .control
        .record_attachment_object(&AttachmentObject {
            account_id: "local".to_owned(),
            sha256: hash.clone(),
            bytes: bytes.len() as i64,
            backend: "local".to_owned(),
            created_at_ms: eggui_control::now_ms() - crate::ATTACHMENT_GC_TTL_MS - 1_000,
        })
        .await
        .expect("record stale object");

    let gate = backend.pending.exclusive().await;
    let registry = backend.pending.clone();
    let hash_for_mark = hash.clone();
    let mark = tokio::spawn(async move { registry.mark("local", &hash_for_mark).await });
    tokio::task::yield_now().await;
    let gc_state = state.clone();
    let gc = tokio::spawn(async move { crate::attachment_gc(gc_state).await });
    tokio::time::sleep(std::time::Duration::from_millis(40)).await;
    assert!(
        !gc.is_finished(),
        "GC must wait for the pending gate before checking and deleting"
    );
    drop(gate);
    let pending = mark.await.expect("mark task joins");
    let response = gc.await.expect("gc task joins");
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        bucket.get(&key).await.is_ok(),
        "GC deleted an object marked while it waited for the gate"
    );
    drop(pending);
}

struct PendingObservingStore {
    inner: LocalBlobStore,
    registry: Arc<crate::blob_ops::pending::PendingPublications>,
    account_id: String,
    writes: std::sync::atomic::AtomicUsize,
    pending_writes: std::sync::atomic::AtomicUsize,
}

impl PendingObservingStore {
    fn observe(&self, sha256: &str) {
        self.writes
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if self.registry.is_pending(&self.account_id, sha256) {
            self.pending_writes
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }
}

#[async_trait]
impl BlobStore for PendingObservingStore {
    async fn put(&self, key: &str, bytes: &[u8], sha256: &str) -> Result<ObjectStat, BlobError> {
        self.observe(sha256);
        self.inner.put(key, bytes, sha256).await
    }

    async fn put_file(
        &self,
        key: &str,
        path: &Path,
        sha256: &str,
        len: u64,
    ) -> Result<ObjectStat, BlobError> {
        self.observe(sha256);
        self.inner.put_file(key, path, sha256, len).await
    }

    async fn get(&self, key: &str) -> Result<Vec<u8>, BlobError> {
        self.inner.get(key).await
    }

    async fn get_verified(&self, key: &str) -> Result<Vec<u8>, BlobError> {
        self.inner.get_verified(key).await
    }

    async fn get_range(
        &self,
        key: &str,
        range: crate::blob::ByteRange,
    ) -> Result<Vec<u8>, BlobError> {
        self.inner.get_range(key, range).await
    }

    async fn delete(&self, key: &str) -> Result<bool, BlobError> {
        self.inner.delete(key).await
    }

    async fn stat(&self, key: &str) -> Result<ObjectStat, BlobError> {
        self.inner.stat(key).await
    }

    async fn list_prefix(&self, prefix: &str) -> Result<Vec<ObjectStat>, BlobError> {
        self.inner.list_prefix(prefix).await
    }
}

#[tokio::test]
async fn h033_bucket_writes_are_marked_pending_before_put_and_cleared_after_publication() {
    let directory = tempfile::tempdir().expect("state directory");
    let registry = Arc::new(crate::blob_ops::pending::PendingPublications::new());
    let account_id = "pending-observe";
    let observing = Arc::new(PendingObservingStore {
        inner: LocalBlobStore::new(directory.path().join("blobs")),
        registry: registry.clone(),
        account_id: account_id.to_owned(),
        writes: 0.into(),
        pending_writes: 0.into(),
    });
    let control = Arc::new(control_store(&directory).await);
    let content = eggui_store::Store::open(directory.path().join("content.sqlite3"))
        .await
        .expect("open content store");
    let attachments = crate::AttachmentStore::with_backend(
        directory.path().join("attachments"),
        crate::AttachmentBackend {
            name: "s3".to_owned(),
            store: Some(observing.clone()),
            account_id: account_id.to_owned(),
            content,
            control,
            cache: Arc::new(crate::blob_ops::cache::BlobReadCache::default()),
            pending: registry.clone(),
        },
    );

    // Non-staged upload put.
    let put = attachments
        .put("note.txt".into(), "text/plain".into(), b"put bytes")
        .await
        .expect("non-staged put");
    assert!(
        !registry.is_pending(account_id, &put.sha256),
        "put clears its mark after the catalogue row is recorded"
    );

    // Artifact and generated/deliverable persist paths.
    let artifact = attachments
        .put_artifact("artifact.html".into(), b"<html>artifact</html>")
        .await
        .expect("artifact put");
    assert!(!registry.is_pending(account_id, &artifact.sha256));
    let persisted = attachments
        .persist(
            "generated.bin".into(),
            crate::StoredKind::Opaque,
            b"generated bytes",
        )
        .await
        .expect("persist");
    assert!(!registry.is_pending(account_id, &persisted.sha256));

    // Staged upload: mark survives the PUT and catalogue publish, and clears
    // only when the publication guard is disarmed (after content registration).
    let staged_path = directory.path().join("staged.txt");
    std::fs::write(&staged_path, b"staged plain text").expect("write staged bytes");
    let staged_hash = sha256_hex(b"staged plain text");
    let staged = crate::upload_staging::StagedUpload::for_test(
        staged_path,
        b"staged plain text".len(),
        staged_hash,
    )
    .expect("wrap staged upload");
    let (record, pending) = attachments
        .prepare_staged("staged.txt".into(), "text/plain".into(), &staged)
        .await
        .expect("prepare staged publication");
    assert!(
        registry.is_pending(account_id, &record.sha256),
        "the staged object stays pending after its bucket PUT"
    );
    attachments
        .publish_staged(&record, &staged)
        .await
        .expect("publish catalogue row");
    assert!(
        registry.is_pending(account_id, &record.sha256),
        "the mark stays until content registration disarms the guard"
    );
    drop(pending);
    assert!(!registry.is_pending(account_id, &record.sha256));

    assert_eq!(
        observing.writes.load(std::sync::atomic::Ordering::SeqCst),
        4
    );
    assert_eq!(
        observing
            .pending_writes
            .load(std::sync::atomic::Ordering::SeqCst),
        4,
        "every bucket PUT must see its pending mark before writing"
    );
}
