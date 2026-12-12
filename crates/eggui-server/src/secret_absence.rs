//! Prove provider credentials stay out of the shared PostgreSQL control plane.
//!
//! The provider itself is written through the node-local production catalog;
//! only its metadata is written through the shared control store.

use eggui_control::provider_access::GlobalProvider;
use eggui_integrations::{ProviderManager, catalog::ConnectionInput};

use crate::pg_test_support::{
    IsolatedPlane, configured_dsn, dump_schema, skip, table_cells, table_names,
};

#[tokio::test]
async fn provider_secret_is_absent_from_shared_postgres_tables_and_dump() {
    if configured_dsn().is_none() {
        skip("EGGUI_TEST_POSTGRES is not set");
        return;
    }

    let plane = IsolatedPlane::create()
        .await
        .unwrap_or_else(|error| panic!("the isolated PostgreSQL plane should open: {error}"));
    let node_data = tempfile::tempdir().unwrap();
    let catalog_path = node_data.path().join("providers.toml");
    let manager = ProviderManager::open(&catalog_path)
        .await
        .expect("the node-local provider catalog should open");

    let proof_id = uuid::Uuid::new_v4().simple().to_string();
    let secret = format!("sk-eggui-proof-{proof_id}");
    let provider_name = format!("H011 secret absence proof {proof_id}");
    let base_url = format!("https://{proof_id}.example.test/v1");
    let discovery_url = format!("https://{proof_id}.example.test/models");

    let summary = manager
        .create(ConnectionInput {
            name: provider_name,
            base_url,
            models_url: Some(discovery_url),
            api_key_env: None,
            api_key: Some(secret.clone()),
            clear_credentials: false,
            clear_models_url: false,
            send_opencode_session: Some(false),
        })
        .await
        .expect("the provider should be created through the production catalog API");
    let connection = manager
        .connection(&summary.id)
        .await
        .expect("the new provider should be present in the node-local catalog");
    let secret_in_memory_catalog = connection.api_key.as_deref() == Some(secret.as_str());
    assert!(
        secret_in_memory_catalog,
        "the node-local catalog should contain the generated provider key"
    );
    let catalog_file = std::fs::read_to_string(&catalog_path)
        .expect("the node-local catalog file should be readable");
    let secret_in_catalog_file = catalog_file.contains(secret.as_str());
    assert!(
        secret_in_catalog_file,
        "the persisted node-local catalog should contain the generated provider key"
    );

    let now = eggui_control::now_ms();
    let provider = GlobalProvider {
        id: connection.id.clone(),
        name: connection.name.clone(),
        kind: "openai-compatible".into(),
        base_url: connection.base_url.clone(),
        discovery_url: connection.models_url.clone(),
        enabled: true,
        created_by: None,
        created_at_ms: now,
        updated_at_ms: now,
    };
    let provider_id = provider.id.clone();
    let created = plane
        .store()
        .save_global_provider(provider.clone(), None, None)
        .await
        .expect("the provider metadata should be saved in the shared control plane");
    assert!(created, "the metadata row should be a new provider");

    let stored = plane
        .store()
        .global_provider(&provider_id)
        .await
        .expect("the provider metadata row should be readable")
        .expect("the provider metadata row should exist");
    let metadata_matches = stored.id == provider.id
        && stored.name == provider.name
        && stored.kind == provider.kind
        && stored.base_url == provider.base_url
        && stored.discovery_url == provider.discovery_url
        && stored.enabled == provider.enabled;
    assert!(
        metadata_matches,
        "the control-plane row should match provider metadata"
    );
    let metadata_fields = [
        stored.name.as_str(),
        stored.kind.as_str(),
        stored.base_url.as_str(),
    ];
    let secret_absent_from_metadata = metadata_fields
        .iter()
        .all(|field| !field.contains(secret.as_str()))
        && stored
            .discovery_url
            .as_deref()
            .is_none_or(|url| !url.contains(secret.as_str()));
    assert!(
        secret_absent_from_metadata,
        "provider metadata fields should not contain the provider key"
    );

    let audits = plane
        .store()
        .list_audit(Some("provider.global.create".into()), None, None, 100)
        .await
        .expect("provider creation audit rows should be readable");
    assert_eq!(
        audits.len(),
        1,
        "the provider write should emit one audit row"
    );
    let provider_audit = audits
        .iter()
        .find(|entry| entry.target.as_deref() == Some(provider_id.as_str()))
        .expect("the provider creation audit row should target this provider");
    let audit_detail_has_expected_metadata = provider_audit
        .detail_json
        .as_deref()
        .and_then(|detail| serde_json::from_str::<serde_json::Value>(detail).ok())
        .and_then(|detail| detail.get("enabled").and_then(|value| value.as_bool()))
        == Some(true);
    assert!(
        audit_detail_has_expected_metadata,
        "the audit detail should contain the enabled metadata only"
    );
    let secret_absent_from_audit_details = audits.iter().all(|entry| {
        !entry
            .detail_json
            .as_deref()
            .unwrap_or_default()
            .contains(secret.as_str())
    });
    assert!(
        secret_absent_from_audit_details,
        "provider audit details should not contain the provider key"
    );

    let tables = table_names(&plane.dsn, &plane.schema)
        .await
        .expect("all base tables in the isolated control plane should be listable");
    assert!(
        !tables.is_empty(),
        "the isolated plane should have base tables"
    );
    let mut cells_scanned = 0;
    let mut secret_cell_matches = 0;
    for table in &tables {
        let cells = table_cells(&plane.dsn, &plane.schema, table)
            .await
            .unwrap_or_else(|error| {
                panic!("every control-plane table should be readable: {error}")
            });
        cells_scanned += cells.len();
        secret_cell_matches += cells
            .iter()
            .filter(|cell| cell.contains(secret.as_str()))
            .count();
    }
    assert_eq!(
        secret_cell_matches, 0,
        "the provider key should be absent from every control-plane table cell"
    );

    let dump = dump_schema(&plane.dsn, &plane.schema)
        .expect("the isolated control plane should be dumpable with pg_dump");
    let dump_bytes = dump.len();
    assert!(!dump.is_empty(), "the schema dump should not be empty");
    let has_provider_table_definition = dump.contains(&format!(
        "Name: global_providers; Type: TABLE; Schema: {}",
        plane.schema
    )) && dump
        .contains(&format!("CREATE TABLE {}.global_providers", plane.schema));
    assert!(
        has_provider_table_definition,
        "the dump should contain the global_providers table definition"
    );
    let has_provider_name = dump.contains(provider.name.as_str());
    assert!(
        has_provider_name,
        "the dump should contain the provider's non-secret name"
    );
    let secret_absent_from_dump = !dump.contains(secret.as_str());
    assert!(
        secret_absent_from_dump,
        "the schema dump should not contain the provider key"
    );

    eprintln!(
        "secret absence proof: local_catalog_memory=true local_catalog_file=true metadata_secret_absent=true audit_secret_absent=true tables={} cells={} table_secret_matches={} dump_bytes={} dump_nonempty=true dump_table_definition=true dump_provider_name=true dump_secret_absent=true",
        tables.len(),
        cells_scanned,
        secret_cell_matches,
        dump_bytes,
    );
    plane
        .close()
        .await
        .unwrap_or_else(|error| panic!("the isolated PostgreSQL plane should close: {error}"));
}
