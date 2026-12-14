//! Hosted deployment policy: startup gates, proxy trust, request allowlists and readiness.
//!
//! EggUI does not terminate TLS. Remote deployments must use an upstream TLS
//! terminator and explicitly trust the forwarding peer.

use http::HeaderMap;
use serde::Serialize;
use std::{
    collections::HashSet,
    net::{IpAddr, SocketAddr},
};

#[cfg(test)]
use std::time::Duration;
use url::Url;

/// Network configuration for the hosted server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicConfig {
    pub bind: SocketAddr,
    pub public_url: Option<String>,
    pub trust_proxy: Option<SocketAddr>,
}

/// Named reason startup was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupRefusalKind {
    InvalidPublicUrl,
    NonHttpsPublicUrl,
    MissingPublicUrl,
    MissingTrustedProxy,
    BootstrapPasswordUnchanged,
}

/// Named operator action that resolves a startup refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupRemedy {
    UseAnHttpsPublicUrl,
    UseAnOriginOnlyPublicUrl,
    ConfigureTheTrustedProxy,
    ChangeTheBootstrapPassword,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartupRefusal {
    pub kind: StartupRefusalKind,
    pub remedy: StartupRemedy,
}

impl StartupRefusal {
    pub const fn code(self) -> &'static str {
        match self.kind {
            StartupRefusalKind::InvalidPublicUrl => "invalid_public_url",
            StartupRefusalKind::NonHttpsPublicUrl => "public_url_must_use_https",
            StartupRefusalKind::MissingPublicUrl => "public_bind_requires_public_url",
            StartupRefusalKind::MissingTrustedProxy => "public_bind_requires_trust_proxy",
            StartupRefusalKind::BootstrapPasswordUnchanged => {
                "public_bind_bootstrap_password_unchanged"
            }
        }
    }

    pub const fn remedy_message(self) -> &'static str {
        match self.remedy {
            StartupRemedy::UseAnHttpsPublicUrl => "set --public-url to an HTTPS origin",
            StartupRemedy::UseAnOriginOnlyPublicUrl => {
                "set --public-url to an HTTPS origin without a path, query, or fragment"
            }
            StartupRemedy::ConfigureTheTrustedProxy => {
                "enable --trust-proxy for the loopback TLS-terminating proxy"
            }
            StartupRemedy::ChangeTheBootstrapPassword => {
                "sign in as admin and change the bootstrap password before remote exposure"
            }
        }
    }

    pub const fn message(self) -> &'static str {
        match self.kind {
            StartupRefusalKind::InvalidPublicUrl => {
                "public URL must be an HTTPS origin without credentials, path, query, or fragment"
            }
            StartupRefusalKind::NonHttpsPublicUrl => {
                "public URL must use HTTPS; EggUI does not provide TLS"
            }
            StartupRefusalKind::MissingPublicUrl => {
                "a non-loopback bind requires an HTTPS public URL"
            }
            StartupRefusalKind::MissingTrustedProxy => {
                "a non-loopback bind requires an explicitly trusted TLS-terminating proxy"
            }
            StartupRefusalKind::BootstrapPasswordUnchanged => {
                "a non-loopback bind is refused while the bootstrap administrator must change its password"
            }
        }
    }
}

/// Validates the startup matrix; local-only operation needs no proxy settings.
pub fn validate_startup(
    config: &PublicConfig,
    bootstrap_must_change_password: bool,
) -> Result<(), StartupRefusal> {
    if let Some(public_url) = config.public_url.as_deref() {
        let parsed = Url::parse(public_url).map_err(|_| {
            refusal(
                StartupRefusalKind::InvalidPublicUrl,
                StartupRemedy::UseAnOriginOnlyPublicUrl,
            )
        })?;
        if parsed.scheme() != "https" {
            return Err(refusal(
                StartupRefusalKind::NonHttpsPublicUrl,
                StartupRemedy::UseAnHttpsPublicUrl,
            ));
        }
        if !is_origin_url(&parsed) {
            return Err(refusal(
                StartupRefusalKind::InvalidPublicUrl,
                StartupRemedy::UseAnOriginOnlyPublicUrl,
            ));
        }
    }
    if !config.bind.ip().is_loopback() {
        if config.public_url.is_none() {
            return Err(refusal(
                StartupRefusalKind::MissingPublicUrl,
                StartupRemedy::UseAnHttpsPublicUrl,
            ));
        }
        if config.trust_proxy.is_none() {
            return Err(refusal(
                StartupRefusalKind::MissingTrustedProxy,
                StartupRemedy::ConfigureTheTrustedProxy,
            ));
        }
        if bootstrap_must_change_password {
            return Err(refusal(
                StartupRefusalKind::BootstrapPasswordUnchanged,
                StartupRemedy::ChangeTheBootstrapPassword,
            ));
        }
    }
    Ok(())
}

fn refusal(kind: StartupRefusalKind, remedy: StartupRemedy) -> StartupRefusal {
    StartupRefusal { kind, remedy }
}

/// Derived Host and Origin sets for the public authority and optional loopback listener.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostOriginAllowlist {
    allowed_hosts: HashSet<String>,
    allowed_origins: HashSet<String>,
}

impl HostOriginAllowlist {
    pub fn from_config(config: &PublicConfig) -> Result<Self, StartupRefusal> {
        let mut allowed_hosts = HashSet::new();
        let mut allowed_origins = HashSet::new();
        if let Some(public_url) = config.public_url.as_deref() {
            let url = Url::parse(public_url).map_err(|_| {
                refusal(
                    StartupRefusalKind::InvalidPublicUrl,
                    StartupRemedy::UseAnOriginOnlyPublicUrl,
                )
            })?;
            if url.scheme() != "https" {
                return Err(refusal(
                    StartupRefusalKind::NonHttpsPublicUrl,
                    StartupRemedy::UseAnHttpsPublicUrl,
                ));
            }
            if !is_origin_url(&url) {
                return Err(refusal(
                    StartupRefusalKind::InvalidPublicUrl,
                    StartupRemedy::UseAnOriginOnlyPublicUrl,
                ));
            }
            let authority = authority_from_url(&url).ok_or_else(|| {
                refusal(
                    StartupRefusalKind::InvalidPublicUrl,
                    StartupRemedy::UseAnOriginOnlyPublicUrl,
                )
            })?;
            allowed_hosts.insert(authority.clone());
            allowed_origins.insert(format!("https://{authority}"));
        }
        let authority = normalize_authority(&config.bind.to_string()).ok_or_else(|| {
            refusal(
                StartupRefusalKind::InvalidPublicUrl,
                StartupRemedy::UseAnOriginOnlyPublicUrl,
            )
        })?;
        allowed_hosts.insert(authority.clone());
        if config.bind.ip().is_loopback() {
            allowed_origins.insert(format!("http://{authority}"));
        }
        Ok(Self {
            allowed_hosts,
            allowed_origins,
        })
    }

    pub fn is_host_allowed(&self, host: &str) -> bool {
        normalize_authority(host).is_some_and(|host| self.allowed_hosts.contains(&host))
    }

    pub fn is_origin_allowed(&self, origin: &str) -> bool {
        normalize_origin(origin).is_some_and(|origin| self.allowed_origins.contains(&origin))
    }

    #[cfg(test)]
    pub fn allowed_hosts(&self) -> &HashSet<String> {
        &self.allowed_hosts
    }
    #[cfg(test)]
    pub fn allowed_origins(&self) -> &HashSet<String> {
        &self.allowed_origins
    }
}

fn is_origin_url(url: &Url) -> bool {
    url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && (url.path().is_empty() || url.path() == "/")
        && url.query().is_none()
        && url.fragment().is_none()
}

fn authority_from_url(url: &Url) -> Option<String> {
    let host = url.host_str()?;
    let mut authority = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_ascii_lowercase()
    };
    if let Some(port) = url.port() {
        authority.push(':');
        authority.push_str(&port.to_string());
    }
    Some(authority)
}

fn normalize_authority(authority: &str) -> Option<String> {
    if authority.is_empty() || authority.chars().any(char::is_whitespace) {
        return None;
    }
    let url = Url::parse(&format!("http://{authority}")).ok()?;
    if !is_origin_url(&url) {
        return None;
    }
    authority_from_url(&url)
}

fn normalize_origin(origin: &str) -> Option<String> {
    let url = Url::parse(origin).ok()?;
    if !matches!(url.scheme(), "http" | "https") || !is_origin_url(&url) {
        return None;
    }
    Some(format!("{}://{}", url.scheme(), authority_from_url(&url)?))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveRequest {
    pub scheme: String,
    pub host: String,
    pub client_addr: IpAddr,
}

pub fn is_trusted_proxy(peer: SocketAddr, config: &PublicConfig) -> bool {
    config.trust_proxy.is_some_and(|trusted| {
        trusted.ip() == peer.ip() && (trusted.port() == 0 || trusted.port() == peer.port())
    })
}

/// Resolve request values; forwarding headers are read only from the configured peer.
pub fn effective_request(
    peer: SocketAddr,
    headers: &HeaderMap,
    config: &PublicConfig,
) -> EffectiveRequest {
    let direct_host = headers
        .get("host")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    let mut result = EffectiveRequest {
        scheme: "http".to_owned(),
        host: if direct_host.is_empty() {
            config.bind.to_string()
        } else {
            direct_host.to_owned()
        },
        client_addr: peer.ip(),
    };
    if !is_trusted_proxy(peer, config) {
        return result;
    }
    if let Some(proto) = rightmost_forwarded_value(headers, "x-forwarded-proto") {
        let proto = proto.to_ascii_lowercase();
        if matches!(proto.as_str(), "http" | "https") {
            result.scheme = proto;
        }
    }
    if let Some(host) = rightmost_forwarded_value(headers, "x-forwarded-host")
        && normalize_authority(host).is_some()
    {
        result.host = host.to_owned();
    }
    if let Some(address) =
        rightmost_forwarded_value(headers, "x-forwarded-for").and_then(parse_forwarded_ip)
    {
        result.client_addr = address;
    }
    result
}

/// Select the rightmost non-empty proxy value. If it is malformed, the caller
/// deliberately falls back to the raw peer rather than trusting an earlier
/// (potentially client-supplied) value.
fn rightmost_forwarded_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(name)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .next_back()
}

fn parse_forwarded_ip(value: &str) -> Option<IpAddr> {
    let unbracketed = value
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(value);
    unbracketed
        .parse::<IpAddr>()
        .ok()
        .or_else(|| value.parse::<SocketAddr>().ok().map(|address| address.ip()))
}

pub fn session_cookie_secure(scheme: &str) -> bool {
    scheme.eq_ignore_ascii_case("https")
}

pub fn hsts_header_value(scheme: &str) -> Option<&'static str> {
    session_cookie_secure(scheme).then_some("max-age=31536000; includeSubDomains")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[allow(dead_code)]
pub enum MigrationState {
    Current,
    InProgress,
    Failed,
}

/// H009: how many accounts are known to be on this binary's content schema, on
/// an older one, or not yet checked. Counts only, never identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ContentSchemaReadiness {
    pub current: i64,
    pub lagging: i64,
    pub unknown: i64,
}

/// Minimal readiness response; it contains no account identifiers or content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReadinessPayload {
    pub control_schema_version: i64,
    pub account_count: i64,
    pub migration_state: MigrationState,
    pub content_schema: ContentSchemaReadiness,
    /// Which control backend this node serves from: `sqlite` or `postgres`.
    pub control_backend: &'static str,
    /// The last control round trip in milliseconds, or `None` when the
    /// control plane did not answer.
    pub control_round_trip_ms: Option<u64>,
    /// H012: this node's place in the cluster. It is absent on a router,
    /// which owns no account and holds no node row.
    pub node: Option<NodeReadiness>,
    /// H013: the durable work queue's state. It is absent when the control
    /// plane cannot answer, so an unreadable queue never fails readiness on
    /// its own.
    pub workers: Option<WorkerReadiness>,
    /// H016: how many accounts do not meet their own backup interval,
    /// including the accounts that have never been backed up.
    pub stale_backup_accounts: usize,
}

/// H013: what the durable work queue reports at readiness.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorkerReadiness {
    /// How many items are queued, leased and failed, per kind.
    pub queue_depth: Vec<QueueDepthReadiness>,
    /// How old the oldest due item is, in milliseconds.
    pub oldest_due_age_ms: Option<i64>,
    /// How many items are leased right now.
    pub leased_count: i64,
    /// The worker that last reported itself alive for this node.
    pub heartbeat: Option<WorkerHeartbeatReadiness>,
}

/// H013: one kind's queue depth.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QueueDepthReadiness {
    pub kind: String,
    pub queued: i64,
    pub leased: i64,
    pub failed: i64,
    pub oldest_due_at_ms: Option<i64>,
}

/// H013: the liveness of the worker that serves this node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorkerHeartbeatReadiness {
    pub node_id: String,
    pub owner_id: String,
    pub last_seen_at_ms: i64,
    pub in_flight_count: usize,
}

/// H012: what a content node reports about itself at readiness.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct NodeReadiness {
    /// This node's id.
    pub node_id: String,
    /// The node's state: `ready`, `draining` or `unreachable`.
    pub state: String,
    /// How many accounts are placed on this node.
    pub placement_count: i64,
    /// When the node last reported itself alive, in milliseconds.
    pub heartbeat_at_ms: i64,
    /// The placement generation the node holds.
    pub generation: i64,
}

pub fn migration_state_for_schema_version(version: i64) -> MigrationState {
    if version == eggui_control::CONTROL_SCHEMA_VERSION {
        MigrationState::Current
    } else {
        // Migrations are completed transactionally before the listener starts.
        // A mismatch while serving therefore means the control plane is not ready.
        MigrationState::Failed
    }
}

#[allow(clippy::too_many_arguments)]
pub fn readiness_payload(
    control_schema_version: i64,
    account_count: i64,
    migration_state: MigrationState,
    content_schema: ContentSchemaReadiness,
    control_backend: &'static str,
    control_round_trip_ms: Option<u64>,
    node: Option<NodeReadiness>,
    workers: Option<WorkerReadiness>,
    stale_backup_accounts: usize,
) -> ReadinessPayload {
    ReadinessPayload {
        control_schema_version,
        account_count,
        migration_state,
        content_schema,
        control_backend,
        control_round_trip_ms,
        node,
        workers,
        stale_backup_accounts,
    }
}

/// Shutdown order: stop accepting, settle in-flight runs up to a bound, then cancel the rest.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GracefulShutdownStep {
    StopAccepting,
    SettleInflight(Duration),
    CancelRemaining,
}

#[cfg(test)]
pub fn graceful_shutdown_sequence(settle_bound: Duration) -> [GracefulShutdownStep; 3] {
    [
        GracefulShutdownStep::StopAccepting,
        GracefulShutdownStep::SettleInflight(settle_bound),
        GracefulShutdownStep::CancelRemaining,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readiness_migration_state_tracks_the_persisted_schema_version() {
        assert_eq!(
            migration_state_for_schema_version(eggui_control::CONTROL_SCHEMA_VERSION),
            MigrationState::Current
        );
        assert_eq!(
            migration_state_for_schema_version(eggui_control::CONTROL_SCHEMA_VERSION - 1),
            MigrationState::Failed
        );
        assert_eq!(
            migration_state_for_schema_version(eggui_control::CONTROL_SCHEMA_VERSION + 1),
            MigrationState::Failed
        );
    }

    fn config(bind: &str, public_url: Option<&str>, trust_proxy: Option<&str>) -> PublicConfig {
        PublicConfig {
            bind: bind.parse().unwrap(),
            public_url: public_url.map(str::to_owned),
            trust_proxy: trust_proxy.map(|address| address.parse().unwrap()),
        }
    }

    fn assert_refusal(
        config: &PublicConfig,
        must_change: bool,
        kind: StartupRefusalKind,
        remedy: StartupRemedy,
    ) {
        let refusal = validate_startup(config, must_change).unwrap_err();
        assert_eq!(refusal.kind, kind);
        assert_eq!(refusal.remedy, remedy);
        assert!(!refusal.message().is_empty());
    }

    #[test]
    fn startup_matrix_allows_loopback_without_public_configuration() {
        assert_eq!(
            validate_startup(&config("127.0.0.1:4173", None, None), true),
            Ok(())
        );
        assert_eq!(
            validate_startup(
                &config(
                    "0.0.0.0:4173",
                    Some("https://eggui.example.test"),
                    Some("127.0.0.1:443")
                ),
                false
            ),
            Ok(())
        );
    }

    #[test]
    fn startup_refusals_name_their_remedies() {
        assert_refusal(
            &config("0.0.0.0:4173", None, Some("127.0.0.1:443")),
            false,
            StartupRefusalKind::MissingPublicUrl,
            StartupRemedy::UseAnHttpsPublicUrl,
        );
        assert_refusal(
            &config(
                "0.0.0.0:4173",
                Some("http://eggui.example.test"),
                Some("127.0.0.1:443"),
            ),
            false,
            StartupRefusalKind::NonHttpsPublicUrl,
            StartupRemedy::UseAnHttpsPublicUrl,
        );
        assert_refusal(
            &config("0.0.0.0:4173", Some("https://eggui.example.test"), None),
            false,
            StartupRefusalKind::MissingTrustedProxy,
            StartupRemedy::ConfigureTheTrustedProxy,
        );
        assert_refusal(
            &config(
                "0.0.0.0:4173",
                Some("https://eggui.example.test"),
                Some("127.0.0.1:443"),
            ),
            true,
            StartupRefusalKind::BootstrapPasswordUnchanged,
            StartupRemedy::ChangeTheBootstrapPassword,
        );
        assert_refusal(
            &config(
                "127.0.0.1:4173",
                Some("https://eggui.example.test/app"),
                None,
            ),
            false,
            StartupRefusalKind::InvalidPublicUrl,
            StartupRemedy::UseAnOriginOnlyPublicUrl,
        );
    }

    #[test]
    fn tls_certificate_flag_is_rejected_as_an_unknown_cli_option() {
        let arguments = vec![
            "serve".to_owned(),
            "--tls-cert".to_owned(),
            "cert.pem".to_owned(),
        ];
        assert_eq!(
            super::super::parse_cli(&arguments).err(),
            Some("unknown option")
        );
    }

    #[test]
    fn allowlists_accept_the_public_and_loopback_authorities_only() {
        let allowlist = HostOriginAllowlist::from_config(&config(
            "127.0.0.1:4173",
            Some("https://eggui.example.test"),
            None,
        ))
        .unwrap();
        assert!(allowlist.is_host_allowed("EGGUI.EXAMPLE.TEST"));
        assert!(allowlist.is_host_allowed("127.0.0.1:4173"));
        assert!(!allowlist.is_host_allowed("foreign.example.test"));
        assert!(allowlist.is_origin_allowed("https://eggui.example.test"));
        assert!(allowlist.is_origin_allowed("http://127.0.0.1:4173"));
        assert!(!allowlist.is_origin_allowed("https://foreign.example.test"));
        assert_eq!(allowlist.allowed_hosts().len(), 2);
        assert_eq!(allowlist.allowed_origins().len(), 2);
        let remote = HostOriginAllowlist::from_config(&config(
            "0.0.0.0:4173",
            Some("https://eggui.example.test"),
            None,
        ))
        .unwrap();
        assert!(remote.is_host_allowed("0.0.0.0:4173"));
        assert!(!remote.is_origin_allowed("http://0.0.0.0:4173"));
    }

    #[test]
    fn forwarding_headers_are_honoured_only_from_the_trusted_peer() {
        let settings = config(
            "0.0.0.0:4173",
            Some("https://eggui.example.test"),
            Some("127.0.0.1:0"),
        );
        let trusted: SocketAddr = "127.0.0.1:54321".parse().unwrap();
        let mut headers = HeaderMap::new();
        headers.insert("host", "internal:4173".parse().unwrap());
        headers.insert("x-forwarded-proto", "http, https".parse().unwrap());
        headers.insert(
            "x-forwarded-host",
            "spoofed.example.test, eggui.example.test".parse().unwrap(),
        );
        headers.insert(
            "x-forwarded-for",
            "203.0.113.9, 198.51.100.7".parse().unwrap(),
        );
        assert!(is_trusted_proxy(trusted, &settings));
        let effective = effective_request(trusted, &headers, &settings);
        assert_eq!(effective.scheme, "https");
        assert_eq!(effective.host, "eggui.example.test");
        assert_eq!(
            effective.client_addr,
            "198.51.100.7".parse::<IpAddr>().unwrap()
        );
        let mut malformed = headers.clone();
        malformed.insert(
            "x-forwarded-for",
            "203.0.113.9, not-an-address".parse().unwrap(),
        );
        assert_eq!(
            effective_request(trusted, &malformed, &settings).client_addr,
            trusted.ip(),
            "a malformed rightmost value must not fall back to a spoofable prefix"
        );
        assert!(session_cookie_secure(&effective.scheme));
        assert_eq!(
            hsts_header_value(&effective.scheme),
            Some("max-age=31536000; includeSubDomains")
        );
        let untrusted: SocketAddr = "127.0.0.2:9443".parse().unwrap();
        let ignored = effective_request(untrusted, &headers, &settings);
        assert!(!is_trusted_proxy(untrusted, &settings));
        assert_eq!(ignored.scheme, "http");
        assert_eq!(ignored.host, "internal:4173");
        assert_eq!(ignored.client_addr, untrusted.ip());
        assert!(!session_cookie_secure(&ignored.scheme));
        assert_eq!(hsts_header_value(&ignored.scheme), None);
    }

    #[test]
    fn readiness_contains_counts_the_backend_and_no_account_identifiers() {
        let body = serde_json::to_value(readiness_payload(
            eggui_control::CONTROL_SCHEMA_VERSION,
            3,
            MigrationState::Current,
            ContentSchemaReadiness {
                current: 2,
                lagging: 1,
                unknown: 0,
            },
            "postgres",
            Some(4),
            None,
            None,
            2,
        ))
        .unwrap();
        assert_eq!(
            body["control_schema_version"],
            eggui_control::CONTROL_SCHEMA_VERSION
        );
        assert_eq!(body["account_count"], 3);
        assert_eq!(body["migration_state"], "current");
        // H009: the content-schema field is three counts over the accounts
        // table. It must not carry an account identifier or any content.
        assert_eq!(body["content_schema"]["current"], 2);
        assert_eq!(body["content_schema"]["lagging"], 1);
        assert_eq!(body["content_schema"]["unknown"], 0);
        // H011: readiness names the backend and its last round trip, so an
        // operator can tell which store answered without opening a shell.
        assert_eq!(body["control_backend"], "postgres");
        assert_eq!(body["control_round_trip_ms"], 4);
        // H016: readiness carries the count of accounts that do not meet
        // their own backup interval.
        assert_eq!(body["stale_backup_accounts"], 2);
        // H012: readiness names the node this process is, when it is one.
        assert!(body["node"].is_null());
        // H013: readiness names the work queue, when the control plane could
        // answer it.
        assert!(body["workers"].is_null());
        assert_eq!(body.as_object().unwrap().len(), 9);
        assert_eq!(body["content_schema"].as_object().unwrap().len(), 3);
        let serialized = body.to_string();
        assert!(!serialized.contains("username"));
        assert!(!serialized.contains("account_id"));
        assert!(!serialized.contains("title"));
    }

    #[test]
    fn graceful_shutdown_orders_stop_settle_then_cancel() {
        assert_eq!(
            graceful_shutdown_sequence(Duration::from_secs(10)),
            [
                GracefulShutdownStep::StopAccepting,
                GracefulShutdownStep::SettleInflight(Duration::from_secs(10)),
                GracefulShutdownStep::CancelRemaining
            ]
        );
    }
}
