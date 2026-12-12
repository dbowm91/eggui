//! H014 server-side attachment-object integration gate.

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

    let referenced_report = gc::delete_object(&store, &control, account_id, &referenced_hash)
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

    let report = gc::delete_object(&store, &control, account_id, &unreferenced_hash)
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

/// H014: an account on the bucket backend keeps its bytes out of the node's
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

    // The delete removes the object and the row.
    assert!(
        attachments
            .delete(&record.id)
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

/// H014: a corrupted object is refused with its own code and is never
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

/// H014: the control plane keeps the backend mode and never a credential.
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
/// H014: an attachment written before the account moved to the bucket is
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
