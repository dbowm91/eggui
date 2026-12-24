#![recursion_limit = "256"]

use std::{
    collections::BTreeMap,
    error::Error,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    process::{Command as StdCommand, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, Method, StatusCode, header},
    response::{
        IntoResponse, Response,
        sse::{Event, Sse},
    },
    routing::post,
};
use futures_util::{StreamExt, stream};
use reqwest::{Client, Response as HttpResponse, redirect::Policy};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::{
    net::TcpListener,
    process::{Child, Command},
    task::{JoinHandle, JoinSet},
};

type BenchError = Box<dyn Error + Send + Sync>;
const SCRATCH_MARKER: &[u8] = b"eggui-bench-owned-scratch-v1
";
const ADMIN_PASSWORD: &str = "bench-admin-password-h006-2026";
const INITIAL_USER_PASSWORD: &str = "bench-initial-password-2026";
const ROTATED_USER_PASSWORD: &str = "bench-rotated-password-2026";
const MOCK_MODEL_ID: &str = "bench-mock";

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Topology {
    Single,
    Router,
}

impl Topology {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "single" => Some(Self::Single),
            "router" => Some(Self::Router),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum ControlBackend {
    Sqlite,
    Postgres,
}

impl ControlBackend {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "sqlite" => Some(Self::Sqlite),
            "postgres" => Some(Self::Postgres),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum AttachmentBackend {
    Local,
    S3,
}

impl AttachmentBackend {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "local" => Some(Self::Local),
            "s3" => Some(Self::S3),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Scenario {
    Idle,
    Stream,
    Replay,
    Crud,
    Open,
    Probe,
}

impl Scenario {
    fn from_str(value: &str) -> Option<Self> {
        match value {
            "idle" => Some(Self::Idle),
            "stream" => Some(Self::Stream),
            "replay" => Some(Self::Replay),
            "crud" => Some(Self::Crud),
            "open" => Some(Self::Open),
            "probe" => Some(Self::Probe),
            _ => None,
        }
    }

    fn has_runs(self) -> bool {
        matches!(self, Self::Stream | Self::Replay | Self::Crud)
    }

    fn needs_active(self) -> bool {
        self.has_runs() || matches!(self, Self::Open)
    }

    fn needs_corpus(self) -> bool {
        matches!(self, Self::Stream | Self::Replay | Self::Open)
    }

    fn replays(self) -> bool {
        matches!(self, Self::Replay)
    }

    fn crud(self) -> bool {
        matches!(self, Self::Crud)
    }
}

#[derive(Debug)]
struct Options {
    scenario: Scenario,
    dry_run: bool,
    stored_accounts: usize,
    active_accounts: usize,
    legacy_accounts: bool,
    stored_accounts_explicit: bool,
    active_accounts_explicit: bool,
    stream_count: usize,
    chunk_count: usize,
    chunk_interval_ms: u64,
    scrape_interval_ms: Option<u64>,
    failure_mode: bool,
    probe_requests: usize,
    probe_rps: usize,
    corpus_bytes: u64,
    corpus_bytes_explicit: bool,
    topology: Topology,
    control_backend: ControlBackend,
    attachment_backend: AttachmentBackend,
    backend_config: Option<PathBuf>,
}

enum Action {
    Help,
    ReportSchema,
    Run(Options),
}

#[derive(Debug, Serialize)]
struct Percentiles {
    p50: Option<f64>,
    p95: Option<f64>,
    p99: Option<f64>,
}

impl Percentiles {
    fn from_samples(samples: &[f64]) -> Self {
        Self {
            p50: percentile(samples, 0.50),
            p95: percentile(samples, 0.95),
            p99: percentile(samples, 0.99),
        }
    }
}

#[derive(Debug, Serialize)]
struct RunMetadata {
    build_profile: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    target_triple: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cpu_model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cpu_cores: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ram_bytes: Option<u64>,
    os: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    os_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    storage_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    storage_free_bytes: Option<u64>,
    stored_accounts: usize,
    active_accounts: usize,
    streams: usize,
    corpus_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    corpus_compressibility_estimate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    corpus_generation: Option<String>,
    control_backend: ControlBackend,
    attachment_backend: AttachmentBackend,
    topology: Topology,
    setup_ms: f64,
}

#[derive(Debug, Serialize)]
struct ProbeRouteReport {
    path: String,
    requests: usize,
    failures: usize,
    http_failures: usize,
    transport_failures: usize,
    latency_ms: Percentiles,
}

#[derive(Debug, Serialize)]
struct ProbeReport {
    request_rate_per_second: usize,
    requested_requests: usize,
    completed_requests: usize,
    failures: usize,
    routes: Vec<ProbeRouteReport>,
}

#[derive(Debug, Serialize)]
struct CorpusOpenReport {
    requested_bytes: u64,
    returned_bytes: u64,
    requests: usize,
    failures: usize,
    latency_ms: Percentiles,
}

/// The counted scope of `eggui_control_ops_total`, matching
/// `eggui_core::metrics::CONTROL_OPS_SCOPE`.
const CONTROL_OPS_SCOPE: &str = "eight_closed_families";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
struct ControlOpsSample {
    measured: bool,
    before: Option<u64>,
    after: Option<u64>,
}

impl ControlOpsSample {
    fn measured(before: u64, after: u64) -> Self {
        Self {
            measured: true,
            before: Some(before),
            after: Some(after),
        }
    }

    fn unmeasured() -> Self {
        Self {
            measured: false,
            before: None,
            after: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
struct ControlOpsByProcess {
    content_node: ControlOpsSample,
    router: ControlOpsSample,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
struct ControlOpsTotals {
    measured: bool,
    before: Option<u64>,
    after: Option<u64>,
}

impl ControlOpsTotals {
    fn measured(before: u64, after: u64) -> Self {
        Self {
            measured: true,
            before: Some(before),
            after: Some(after),
        }
    }

    fn unmeasured() -> Self {
        Self {
            measured: false,
            before: None,
            after: None,
        }
    }
}

/// Combine the content-node and router-process control counts for a report.
///
/// A single-node run has no router process, so only content-node counts are
/// summed. A router-topology run reports both processes separately and sums
/// them only when both scrapes were measured and neither sum overflows.
fn control_ops_by_process(
    topology: Topology,
    content_before: u64,
    content_after: u64,
    router_before: Option<u64>,
    router_after: Option<u64>,
) -> (ControlOpsByProcess, ControlOpsTotals) {
    let content_node = ControlOpsSample::measured(content_before, content_after);
    let router = if topology == Topology::Router {
        match (router_before, router_after) {
            (Some(before), Some(after)) => ControlOpsSample::measured(before, after),
            _ => ControlOpsSample::unmeasured(),
        }
    } else {
        ControlOpsSample::unmeasured()
    };
    let summed = match topology {
        Topology::Single => ControlOpsTotals::measured(content_before, content_after),
        Topology::Router => match (router_before, router_after) {
            (Some(router_before), Some(router_after)) => match (
                content_before.checked_add(router_before),
                content_after.checked_add(router_after),
            ) {
                (Some(before), Some(after)) => ControlOpsTotals::measured(before, after),
                _ => ControlOpsTotals::unmeasured(),
            },
            _ => ControlOpsTotals::unmeasured(),
        },
    };
    (
        ControlOpsByProcess {
            content_node,
            router,
        },
        summed,
    )
}

#[derive(Debug, Serialize)]
struct Report {
    scenario: Scenario,
    account_count: usize,
    stream_count: usize,
    wall_duration_ms: f64,
    first_event_ms: Percentiles,
    inter_event_interval_ms: Percentiles,
    run_completion_ms: Percentiles,
    peak_rss_bytes: Option<u64>,
    metrics_before: String,
    metrics_after: String,
    control_ops_scope: &'static str,
    control_ops_by_process: ControlOpsByProcess,
    control_ops_summed: ControlOpsTotals,
    run_metadata: RunMetadata,
    #[serde(skip_serializing_if = "Option::is_none")]
    probe: Option<ProbeReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    corpus_open: Option<CorpusOpenReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scrape: Option<ScrapeReport>,
}

#[derive(Debug, Serialize)]
struct ScrapeReport {
    interval_ms: u64,
    requests: usize,
    failures: usize,
    latency_ms: Percentiles,
}

#[derive(Default)]
struct ScrapeSamples {
    requests: usize,
    failures: usize,
    latency_ms: Vec<f64>,
}

struct AdminScrapeTask {
    interval_ms: u64,
    stop: tokio::sync::oneshot::Sender<()>,
    task: JoinHandle<ScrapeSamples>,
}

impl AdminScrapeTask {
    async fn stop(self) -> ScrapeReport {
        let _ = self.stop.send(());
        let samples = self.task.await.unwrap_or_default();
        ScrapeReport {
            interval_ms: self.interval_ms,
            requests: samples.requests,
            failures: samples.failures,
            latency_ms: Percentiles::from_samples(&samples.latency_ms),
        }
    }
}

#[derive(Clone)]
struct MockConfig {
    chunk_count: usize,
    chunk_interval: Duration,
    failure_mode: bool,
}

#[derive(Clone)]
struct MockState(Arc<MockConfig>);

struct MockServer {
    address: SocketAddr,
    task: JoinHandle<()>,
}

impl MockServer {
    fn address(&self) -> SocketAddr {
        self.address
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[derive(Debug)]
struct Scratch {
    root: PathBuf,
    target: PathBuf,
    data_dir: PathBuf,
    config_dir: PathBuf,
    home_dir: PathBuf,
    temp_dir: PathBuf,
}

#[derive(Clone)]
struct ApiClient {
    client: Client,
    base: String,
    origin: String,
    cookie: Arc<Mutex<Option<String>>>,
}

struct BenchUser {
    account_id: String,
    username: String,
    api: ApiClient,
}

struct AccountFixture {
    active_users: Vec<BenchUser>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ServerRateLimits {
    account_requests_per_minute: u32,
    account_burst: u32,
    address_requests_per_minute: u32,
    address_burst: u32,
    _max_sse_streams_per_account: usize,
}

impl ServerRateLimits {
    fn from_settings(settings: &Value) -> io::Result<Self> {
        fn read_u32(settings: &Value, key: &str) -> io::Result<u32> {
            settings
                .get(key)
                .and_then(Value::as_u64)
                .and_then(|value| u32::try_from(value).ok())
                .ok_or_else(|| invalid_input(&format!("admin server settings missing valid {key}")))
        }

        let max_sse_streams_per_account = settings
            .get("max_sse_streams_per_account")
            .and_then(Value::as_u64)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or_else(|| {
                invalid_input("admin server settings missing valid max_sse_streams_per_account")
            })?;
        Ok(Self {
            account_requests_per_minute: read_u32(settings, "account_requests_per_minute")?,
            account_burst: read_u32(settings, "account_burst")?,
            address_requests_per_minute: read_u32(settings, "address_requests_per_minute")?,
            address_burst: read_u32(settings, "address_burst")?,
            _max_sse_streams_per_account: max_sse_streams_per_account,
        })
    }

    fn restore_request_budgets(self) -> Value {
        json!({
            "account_requests_per_minute": self.account_requests_per_minute,
            "account_burst": self.account_burst,
            "address_requests_per_minute": self.address_requests_per_minute,
            "address_burst": self.address_burst
        })
    }
}

fn fixture_setup_budget_payload() -> Value {
    json!({
        "account_requests_per_minute": 60000,
        "account_burst": 10000,
        "address_requests_per_minute": 60000,
        "address_burst": 10000
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ServerRole {
    Single,
    Content,
    Router,
}

impl ServerRole {
    fn as_str(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Content => "content",
            Self::Router => "router",
        }
    }
}

struct CorpusObject {
    attachment_id: String,
    bytes: u64,
}

struct CorpusFixture {
    objects: Vec<CorpusObject>,
    bytes: u64,
    compressibility_estimate: Option<f64>,
}

struct ProbeSample {
    path: String,
    latency_ms: f64,
    status: Option<u16>,
    transport_failure: bool,
}

struct BackendFiles {
    attachment_backend: AttachmentBackend,
    control_password_file: Option<PathBuf>,
    s3_bucket: Option<String>,
    s3_region: Option<String>,
    s3_endpoint: Option<String>,
    s3_credentials_file: Option<PathBuf>,
}

#[derive(Default)]
struct RunTiming {
    first_event_ms: Option<f64>,
    inter_event_ms: Vec<f64>,
    completion_ms: Option<f64>,
}

#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("eggui-bench: {error}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), BenchError> {
    match parse_args(std::env::args().skip(1))? {
        Action::Help => print_help(),
        Action::ReportSchema => {
            println!("{}", serde_json::to_string_pretty(&report_schema())?);
        }
        Action::Run(options) if options.dry_run => {
            let stream_count = if options.scenario.has_runs() {
                options.stream_count
            } else {
                0
            };
            let preview = json!({
                "dry_run": true,
                "scenario": options.scenario,
                "account_count": options.stored_accounts,
                "stored_accounts": options.stored_accounts,
                "active_accounts": options.active_accounts,
                "stream_count": stream_count,
                "scrape_interval_ms": options.scrape_interval_ms,
                "corpus_bytes": options.corpus_bytes,
                "topology": options.topology,
                "control_backend": options.control_backend,
                "attachment_backend": options.attachment_backend,
                "scratch_root": "target/bench-*",
                "report_schema": report_schema(),
            });
            println!("{}", serde_json::to_string_pretty(&preview)?);
        }
        Action::Run(options) => run_benchmark(options).await?,
    }
    Ok(())
}

fn parse_args(args: impl IntoIterator<Item = String>) -> io::Result<Action> {
    let args = args.into_iter().collect::<Vec<_>>();
    if args.is_empty() || args.iter().any(|arg| arg == "--help" || arg == "-h") {
        return Ok(Action::Help);
    }
    if args[0] == "report-schema" {
        if args.len() != 1 {
            return Err(invalid_input("report-schema takes no options"));
        }
        return Ok(Action::ReportSchema);
    }
    let scenario = Scenario::from_str(&args[0]).ok_or_else(|| {
        invalid_input("expected idle, stream, replay, crud, open, probe, or report-schema")
    })?;
    let mut options = Options {
        scenario,
        dry_run: false,
        stored_accounts: 3,
        active_accounts: if scenario.needs_active() { 3 } else { 0 },
        legacy_accounts: false,
        stored_accounts_explicit: false,
        active_accounts_explicit: false,
        stream_count: 2,
        chunk_count: 5,
        chunk_interval_ms: 5,
        scrape_interval_ms: None,
        failure_mode: false,
        probe_requests: 90,
        probe_rps: 10,
        corpus_bytes: 0,
        corpus_bytes_explicit: false,
        topology: Topology::Single,
        control_backend: ControlBackend::Sqlite,
        attachment_backend: AttachmentBackend::Local,
        backend_config: None,
    };
    let mut index = 1;
    while index < args.len() {
        match args[index].as_str() {
            "--dry-run" => options.dry_run = true,
            "--failure-mode" => options.failure_mode = true,
            "--accounts" => {
                index += 1;
                options.stored_accounts = parse_number(&args, index, "--accounts")?;
                options.legacy_accounts = true;
            }
            "--stored-accounts" => {
                index += 1;
                options.stored_accounts = parse_number(&args, index, "--stored-accounts")?;
                options.stored_accounts_explicit = true;
            }
            "--active-accounts" => {
                index += 1;
                options.active_accounts = parse_number(&args, index, "--active-accounts")?;
                options.active_accounts_explicit = true;
            }
            "--streams" => {
                index += 1;
                options.stream_count = parse_number(&args, index, "--streams")?;
            }
            "--chunks" => {
                index += 1;
                options.chunk_count = parse_number(&args, index, "--chunks")?;
            }
            "--chunk-interval-ms" => {
                index += 1;
                options.chunk_interval_ms = parse_number(&args, index, "--chunk-interval-ms")?;
            }
            "--scrape-interval-ms" => {
                index += 1;
                options.scrape_interval_ms =
                    Some(parse_number(&args, index, "--scrape-interval-ms")?);
            }
            "--probe-requests" => {
                index += 1;
                options.probe_requests = parse_number(&args, index, "--probe-requests")?;
            }
            "--probe-rps" => {
                index += 1;
                options.probe_rps = parse_number(&args, index, "--probe-rps")?;
            }
            "--corpus-bytes" => {
                index += 1;
                options.corpus_bytes = parse_number(&args, index, "--corpus-bytes")?;
                options.corpus_bytes_explicit = true;
            }
            "--topology" => {
                index += 1;
                options.topology = args
                    .get(index)
                    .and_then(|value| Topology::parse(value))
                    .ok_or_else(|| invalid_input("--topology accepts single or router"))?;
            }
            "--control-backend" => {
                index += 1;
                options.control_backend = args
                    .get(index)
                    .and_then(|value| ControlBackend::parse(value))
                    .ok_or_else(|| invalid_input("--control-backend accepts sqlite or postgres"))?;
            }
            "--attachment-backend" => {
                index += 1;
                options.attachment_backend = args
                    .get(index)
                    .and_then(|value| AttachmentBackend::parse(value))
                    .ok_or_else(|| invalid_input("--attachment-backend accepts local or s3"))?;
            }
            "--backend-config" => {
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| invalid_input("--backend-config needs a private file path"))?;
                options.backend_config = Some(PathBuf::from(value));
            }
            flag => return Err(invalid_input(&format!("unknown option: {flag}"))),
        }
        index += 1;
    }
    if options.legacy_accounts
        && (options.stored_accounts_explicit || options.active_accounts_explicit)
    {
        return Err(invalid_input(
            "--accounts cannot be combined with --stored-accounts or --active-accounts",
        ));
    }
    if options.legacy_accounts {
        if !(1..=1000).contains(&options.stored_accounts) {
            return Err(invalid_input("--accounts must be between 1 and 1000"));
        }
        options.active_accounts = if scenario.needs_active() {
            options.stored_accounts
        } else {
            0
        };
    } else if !options.active_accounts_explicit {
        options.active_accounts = if scenario.needs_active() {
            if options.stored_accounts_explicit {
                options.stored_accounts.min(options.stream_count.max(1))
            } else {
                3.min(options.stored_accounts)
            }
        } else {
            0
        };
    }
    if options.attachment_backend == AttachmentBackend::S3
        && options.scenario.needs_corpus()
        && !options.corpus_bytes_explicit
    {
        options.corpus_bytes = GIB;
    }
    if options.stored_accounts > 10_000 {
        return Err(invalid_input(
            "--stored-accounts must be between 0 and 10000",
        ));
    }
    if options.active_accounts > options.stored_accounts {
        return Err(invalid_input(
            "--active-accounts cannot exceed --stored-accounts",
        ));
    }
    if options.active_accounts > 10_000 {
        return Err(invalid_input("--active-accounts must be at most 10000"));
    }
    if scenario.needs_active() && options.active_accounts == 0 {
        return Err(invalid_input(
            "this scenario requires at least one active account",
        ));
    }
    if !(1..=256).contains(&options.stream_count) {
        return Err(invalid_input("--streams must be between 1 and 256"));
    }
    if !(1..=500).contains(&options.chunk_count) {
        return Err(invalid_input("--chunks must be between 1 and 500"));
    }
    if options.chunk_interval_ms > 500 {
        return Err(invalid_input(
            "--chunk-interval-ms must be between 0 and 500",
        ));
    }
    if let Some(interval_ms) = options.scrape_interval_ms {
        if !(1..=60_000).contains(&interval_ms) {
            return Err(invalid_input(
                "--scrape-interval-ms must be between 1 and 60000",
            ));
        }
        if !scenario.has_runs() {
            return Err(invalid_input(
                "--scrape-interval-ms is only supported for stream, replay, and crud scenarios",
            ));
        }
    }
    if !(1..=10_000).contains(&options.probe_requests) {
        return Err(invalid_input(
            "--probe-requests must be between 1 and 10000",
        ));
    }
    if !(1..=1000).contains(&options.probe_rps) {
        return Err(invalid_input("--probe-rps must be between 1 and 1000"));
    }
    if !options.corpus_bytes_explicit && options.scenario.needs_corpus() {
        options.corpus_bytes = GIB;
    }
    if scenario.needs_corpus() && options.corpus_bytes < GIB {
        return Err(invalid_input(
            "stream, replay, and open scenarios require a corpus of at least 1 GiB",
        ));
    }
    if options.corpus_bytes_explicit && options.corpus_bytes > 0 && !scenario.needs_corpus() {
        return Err(invalid_input(
            "--corpus-bytes is only supported for stream, replay, and open scenarios",
        ));
    }
    if options.attachment_backend == AttachmentBackend::S3 {
        if scenario.needs_corpus() && options.active_accounts == 0 {
            return Err(invalid_input(
                "the S3 attachment scenarios require at least one active account and a corpus of at least 1 GiB",
            ));
        }
        if options.backend_config.is_none() {
            return Err(invalid_input(
                "--attachment-backend s3 requires --backend-config with private S3 settings",
            ));
        }
    }
    if options.control_backend == ControlBackend::Postgres && options.backend_config.is_none() {
        return Err(invalid_input(
            "--control-backend postgres requires --backend-config for a dedicated empty bench database",
        ));
    }
    if options.topology == Topology::Router && options.control_backend != ControlBackend::Postgres {
        return Err(invalid_input(
            "--topology router requires --control-backend postgres so router and content node share the control plane",
        ));
    }
    Ok(Action::Run(options))
}

fn parse_number<T: std::str::FromStr>(args: &[String], index: usize, flag: &str) -> io::Result<T> {
    args.get(index)
        .ok_or_else(|| invalid_input(&format!("{flag} needs a value")))?
        .parse()
        .map_err(|_| invalid_input(&format!("{flag} expects a non-negative integer")))
}

fn invalid_input(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.to_owned())
}

fn print_help() {
    println!(
        "Usage:
  eggui-bench <idle|stream|replay|crud|open|probe> [--accounts N | --stored-accounts N --active-accounts N] [--streams N] [--chunks N] [--chunk-interval-ms N] [--scrape-interval-ms N] [--probe-requests N] [--probe-rps N] [--corpus-bytes N] [--topology single|router] [--control-backend sqlite|postgres] [--attachment-backend local|s3] [--backend-config PRIVATE_FILE] [--failure-mode] [--dry-run]
  eggui-bench report-schema

--accounts preserves the legacy behavior: it creates N stored accounts and activates all N for run scenarios. --stored-accounts supports 0..10000 fixtures; --active-accounts defaults to a bounded stream-sized pool (or zero for idle/probe). --scrape-interval-ms enables authenticated admin metrics GETs during stream/replay/crud runs (1..60000 ms; disabled by default). Stream/replay/open default to a deterministic 1 GiB attachment corpus. The private --backend-config file accepts EGGUI_CONTROL_DSN, EGGUI_CONTROL_PASSWORD, EGGUI_S3_BUCKET, EGGUI_S3_REGION, EGGUI_S3_ENDPOINT, EGGUI_S3_ACCESS_KEY, EGGUI_S3_SECRET_KEY, and EGGUI_S3_CREDENTIALS_FILE; keep it mode 600. Postgres must be a dedicated empty bench database. Secrets are passed only through private scratch files or child environment, never command arguments or reports. Router topology uses the product binary's content and router roles and requires shared Postgres.

The live harness starts the sibling eggui server binary with fresh data and config directories under target/bench-*. Build it first with cargo build -p eggui-server --bin eggui. Reports are written inside the created scratch directory."
    );
}

fn report_schema() -> Value {
    let percentiles = json!({
        "type": ["object", "null"],
        "properties": {
            "p50": { "type": ["number", "null"] },
            "p95": { "type": ["number", "null"] },
            "p99": { "type": ["number", "null"] }
        },
        "required": ["p50", "p95", "p99"]
    });
    let control_ops_sample = json!({
        "type": "object",
        "required": ["measured", "before", "after"],
        "properties": {
            "measured": { "type": "boolean" },
            "before": { "type": ["integer", "null"], "minimum": 0 },
            "after": { "type": ["integer", "null"], "minimum": 0 }
        }
    });
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "type": "object",
        "required": [
            "scenario", "account_count", "stream_count", "wall_duration_ms",
            "first_event_ms", "inter_event_interval_ms", "run_completion_ms",
            "peak_rss_bytes", "metrics_before", "metrics_after"
        ],
        "properties": {
            "scenario": { "enum": ["idle", "stream", "replay", "crud", "open", "probe"] },
            "account_count": { "type": "integer", "minimum": 0 },
            "stream_count": { "type": "integer", "minimum": 0 },
            "wall_duration_ms": { "type": "number", "minimum": 0 },
            "first_event_ms": percentiles,
            "inter_event_interval_ms": percentiles,
            "run_completion_ms": percentiles,
            "peak_rss_bytes": { "type": ["integer", "null"], "minimum": 0 },
            "metrics_before": { "type": "string" },
            "metrics_after": { "type": "string" },
            "control_ops_scope": { "enum": [CONTROL_OPS_SCOPE] },
            "control_ops_by_process": {
                "type": "object",
                "required": ["content_node", "router"],
                "properties": {
                    "content_node": control_ops_sample.clone(),
                    "router": control_ops_sample.clone()
                }
            },
            "control_ops_summed": control_ops_sample,
            "run_metadata": {
                "type": "object",
                "properties": {
                    "build_profile": { "enum": ["release", "debug"] },
                    "target_triple": { "type": ["string", "null"] },
                    "cpu_model": { "type": ["string", "null"] },
                    "cpu_cores": { "type": ["integer", "null"], "minimum": 0 },
                    "ram_bytes": { "type": ["integer", "null"], "minimum": 0 },
                    "os": { "type": "string" },
                    "os_version": { "type": ["string", "null"] },
                    "storage_type": { "type": ["string", "null"] },
                    "storage_free_bytes": { "type": ["integer", "null"], "minimum": 0 },
                    "stored_accounts": { "type": "integer", "minimum": 0 },
                    "active_accounts": { "type": "integer", "minimum": 0 },
                    "streams": { "type": "integer", "minimum": 0 },
                    "corpus_bytes": { "type": "integer", "minimum": 0 },
                    "corpus_compressibility_estimate": { "type": ["number", "null"], "minimum": 0, "maximum": 1 },
                    "corpus_generation": { "type": ["string", "null"] },
                    "control_backend": { "enum": ["sqlite", "postgres"] },
                    "attachment_backend": { "enum": ["local", "s3"] },
                    "topology": { "enum": ["single", "router"] },
                    "setup_ms": { "type": "number", "minimum": 0 }
                }
            },
            "probe": {
                "type": "object",
                "required": ["request_rate_per_second", "requested_requests", "completed_requests", "failures", "routes"],
                "properties": {
                    "request_rate_per_second": { "type": "integer", "minimum": 1 },
                    "requested_requests": { "type": "integer", "minimum": 0 },
                    "completed_requests": { "type": "integer", "minimum": 0 },
                    "failures": { "type": "integer", "minimum": 0 },
                    "routes": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "required": ["path", "requests", "failures", "http_failures", "transport_failures", "latency_ms"],
                            "properties": {
                                "path": { "type": "string" },
                                "requests": { "type": "integer", "minimum": 0 },
                                "failures": { "type": "integer", "minimum": 0 },
                                "http_failures": { "type": "integer", "minimum": 0 },
                                "transport_failures": { "type": "integer", "minimum": 0 },
                                "latency_ms": percentiles
                            }
                        }
                    }
                }
            },
            "corpus_open": {
                "type": "object",
                "required": ["requested_bytes", "returned_bytes", "requests", "failures", "latency_ms"],
                "properties": {
                    "requested_bytes": { "type": "integer", "minimum": 0 },
                    "returned_bytes": { "type": "integer", "minimum": 0 },
                    "requests": { "type": "integer", "minimum": 0 },
                    "failures": { "type": "integer", "minimum": 0 },
                    "latency_ms": percentiles
                }
            },
            "scrape": {
                "type": "object",
                "required": ["interval_ms", "requests", "failures", "latency_ms"],
                "properties": {
                    "interval_ms": { "type": "integer", "minimum": 1, "maximum": 60000 },
                    "requests": { "type": "integer", "minimum": 0 },
                    "failures": { "type": "integer", "minimum": 0 },
                    "latency_ms": percentiles
                }
            }
        }
    })
}

fn percentile(samples: &[f64], quantile: f64) -> Option<f64> {
    if samples.is_empty() || !(0.0..=1.0).contains(&quantile) {
        return None;
    }
    let mut ordered = samples.to_vec();
    ordered.sort_by(f64::total_cmp);
    let rank = ((quantile * ordered.len() as f64).ceil() as usize).max(1);
    ordered.get(rank - 1).copied()
}

async fn start_mock_provider(config: MockConfig) -> io::Result<MockServer> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let address = listener.local_addr()?;
    let app = Router::new()
        .route("/v1/chat/completions", post(mock_chat_completions))
        .with_state(MockState(Arc::new(config)));
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Ok(MockServer { address, task })
}

async fn mock_chat_completions(
    State(state): State<MockState>,
    Json(_request): Json<Value>,
) -> Response {
    if state.0.failure_mode {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({
                "error": {
                    "message": "configured bench mock failure",
                    "type": "server_error"
                }
            })),
        )
            .into_response();
    }

    let chunk_count = state.0.chunk_count;
    let chunk_interval = state.0.chunk_interval;
    let events = stream::unfold(
        (0usize, chunk_count, chunk_interval),
        |(index, chunk_count, interval)| async move {
            if index < chunk_count {
                if index > 0 && !interval.is_zero() {
                    tokio::time::sleep(interval).await;
                }
                let payload = json!({
                    "id": "chatcmpl-eggui-bench",
                    "object": "chat.completion.chunk",
                    "model": MOCK_MODEL_ID,
                    "choices": [{
                        "index": 0,
                        "delta": { "content": format!("bench-chunk-{index} ") },
                        "finish_reason": null
                    }]
                })
                .to_string();
                Some((
                    Ok::<Event, std::convert::Infallible>(Event::default().data(payload)),
                    (index + 1, chunk_count, interval),
                ))
            } else if index == chunk_count {
                let payload = json!({
                    "id": "chatcmpl-eggui-bench",
                    "object": "chat.completion.chunk",
                    "model": MOCK_MODEL_ID,
                    "choices": [{
                        "index": 0,
                        "delta": {},
                        "finish_reason": "stop"
                    }]
                })
                .to_string();
                Some((
                    Ok(Event::default().data(payload)),
                    (index + 1, chunk_count, interval),
                ))
            } else if index == chunk_count + 1 {
                Some((
                    Ok(Event::default().data("[DONE]")),
                    (index + 1, chunk_count, interval),
                ))
            } else {
                None
            }
        },
    );
    Sse::new(events).into_response()
}

impl Scratch {
    fn create() -> io::Result<Self> {
        let package_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let workspace_root = package_dir
            .parent()
            .and_then(Path::parent)
            .ok_or_else(|| invalid_input("cannot resolve workspace root"))?
            .canonicalize()?;
        let target = workspace_root.join("target");
        match fs::symlink_metadata(&target) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(invalid_input("refusing a symlinked target directory"));
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => fs::create_dir(&target)?,
            Err(error) => return Err(error),
        }
        let target = target.canonicalize()?;
        if !target.starts_with(&workspace_root) {
            return Err(invalid_input("target directory is outside the workspace"));
        }
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let mut root = None;
        for attempt in 0..100_u32 {
            let candidate = target.join(format!(
                "bench-{timestamp:x}-{}-{attempt}",
                std::process::id()
            ));
            match fs::create_dir(&candidate) {
                Ok(()) => {
                    root = Some(candidate);
                    break;
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        let root =
            root.ok_or_else(|| io::Error::other("could not allocate a fresh bench directory"))?;
        let marker = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(root.join(".eggui-bench-owned"))?;
        write_marker(marker)?;
        let scratch = Self {
            data_dir: root.join("data"),
            config_dir: root.join("config"),
            home_dir: root.join("home"),
            temp_dir: root.join("tmp"),
            root,
            target,
        };
        for path in [
            &scratch.data_dir,
            &scratch.config_dir,
            &scratch.home_dir,
            &scratch.temp_dir,
        ] {
            fs::create_dir(path)?;
        }
        scratch.verify_ownership()?;
        Ok(scratch)
    }

    fn verify_ownership(&self) -> io::Result<()> {
        let root = self.root.canonicalize()?;
        let target = self.target.canonicalize()?;
        if !root.starts_with(&target)
            || !root
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("bench-"))
            || fs::read(root.join(".eggui-bench-owned"))? != SCRATCH_MARKER
            || !self.data_dir.is_dir()
            || !self.config_dir.is_dir()
        {
            return Err(invalid_input(
                "scratch ownership check failed; refusing to continue",
            ));
        }
        Ok(())
    }
}

fn final_client_origin(topology: Topology, base: &str) -> String {
    match topology {
        Topology::Router => BENCH_PUBLIC_URL.to_owned(),
        Topology::Single => base.to_owned(),
    }
}

fn write_marker(mut file: File) -> io::Result<()> {
    file.write_all(SCRATCH_MARKER)?;
    file.sync_all()
}

impl ApiClient {
    fn new(base: String) -> Result<Self, BenchError> {
        let client = Client::builder()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(600))
            .build()?;
        Ok(Self {
            client,
            origin: base.clone(),
            base,
            cookie: Arc::new(Mutex::new(None)),
        })
    }

    fn request(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        let mut request = self
            .client
            .request(method.clone(), format!("{}{path}", self.base));
        if method != Method::GET {
            request = request.header(header::ORIGIN, &self.origin);
        }
        if let Some(cookie) = self
            .cookie
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
        {
            request = request.header(header::COOKIE, cookie);
        }
        request
    }

    async fn send_json(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<HttpResponse, BenchError> {
        let mut request = self.request(method, path);
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await?;
        self.capture_cookie(response.headers());
        Ok(response)
    }

    fn capture_cookie(&self, headers: &HeaderMap) {
        for value in headers.get_all(header::SET_COOKIE) {
            let Ok(value) = value.to_str() else {
                continue;
            };
            let Some(pair) = value.split(';').next() else {
                continue;
            };
            if pair.starts_with("eggui_session=") {
                *self
                    .cookie
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(pair.to_owned());
            }
        }
    }

    async fn json(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
        expected: StatusCode,
    ) -> Result<Value, BenchError> {
        let response = self.send_json(method, path, body).await?;
        let response = expect_status(response, expected).await?;
        Ok(response.json().await?)
    }

    async fn setup_json(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
        expected: StatusCode,
    ) -> Result<Value, BenchError> {
        let response = self
            .send_setup_with_retry(|| {
                let mut request = self.request(method.clone(), path);
                if let Some(body) = body.clone() {
                    request = request.json(&body);
                }
                request
            })
            .await?;
        let response = expect_status(response, expected).await?;
        Ok(response.json().await?)
    }

    async fn send_setup_with_retry(
        &self,
        mut build_request: impl FnMut() -> reqwest::RequestBuilder,
    ) -> Result<HttpResponse, BenchError> {
        for attempt in 0..MAX_SETUP_ATTEMPTS {
            let response = build_request().send().await?;
            self.capture_cookie(response.headers());
            if response.status() != StatusCode::TOO_MANY_REQUESTS
                || attempt + 1 == MAX_SETUP_ATTEMPTS
            {
                return Ok(response);
            }
            let delay = setup_retry_delay(response.headers());
            drop(response);
            tokio::time::sleep(delay).await;
        }
        Err(io::Error::other("setup request retry loop ended unexpectedly").into())
    }

    async fn text(&self, path: &str, expected: StatusCode) -> Result<String, BenchError> {
        let response = self.send_json(Method::GET, path, None).await?;
        Ok(expect_status(response, expected).await?.text().await?)
    }
}

impl ApiClient {
    fn at_base(&self, base: String) -> Self {
        Self {
            client: self.client.clone(),
            base,
            origin: self.origin.clone(),
            cookie: self.cookie.clone(),
        }
    }

    async fn upload_attachment(&self, filename: &str, body: Vec<u8>) -> Result<Value, BenchError> {
        let response = self
            .send_setup_with_retry(|| {
                self.request(Method::POST, "/api/v1/attachments")
                    .header(header::CONTENT_TYPE, "application/octet-stream")
                    .header("x-eggui-filename", filename)
                    .body(body.clone())
            })
            .await?;
        let response = expect_status(response, StatusCode::CREATED).await?;
        Ok(response.json().await?)
    }

    async fn download_attachment(&self, attachment_id: &str) -> Result<Vec<u8>, BenchError> {
        let response = self
            .send_json(
                Method::GET,
                &format!("/api/v1/attachments/{attachment_id}"),
                None,
            )
            .await?;
        let response = expect_status(response, StatusCode::OK).await?;
        Ok(response.bytes().await?.to_vec())
    }
}

fn start_admin_scrape(admin: ApiClient, interval_ms: u64) -> AdminScrapeTask {
    let (stop, mut stop_signal) = tokio::sync::oneshot::channel();
    let interval = Duration::from_millis(interval_ms);
    let task = tokio::spawn(async move {
        let mut ticker = tokio::time::interval_at(tokio::time::Instant::now() + interval, interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut samples = ScrapeSamples::default();
        loop {
            tokio::select! {
                biased;
                _ = &mut stop_signal => break,
                _ = ticker.tick() => {
                    let started = Instant::now();
                    let succeeded = scrape_metrics_once(&admin).await;
                    samples.requests += 1;
                    if !succeeded {
                        samples.failures += 1;
                    }
                    samples.latency_ms.push(started.elapsed().as_secs_f64() * 1000.0);
                }
            }
        }
        samples
    });
    AdminScrapeTask {
        interval_ms,
        stop,
        task,
    }
}

async fn scrape_metrics_once(admin: &ApiClient) -> bool {
    matches!(
        tokio::time::timeout(Duration::from_secs(5), async {
            let response = admin
                .send_json(Method::GET, "/api/v1/admin/metrics", None)
                .await?;
            let succeeded = response.status() == StatusCode::OK;
            response.bytes().await?;
            Ok::<bool, BenchError>(succeeded)
        })
        .await,
        Ok(Ok(true))
    )
}

/// Sum only the eight-family control counter series, ignoring HELP/TYPE.
fn control_ops_total(metrics: &str) -> u64 {
    metrics
        .lines()
        .filter(|line| {
            !line.starts_with('#')
                && (line.starts_with("eggui_control_ops_total{")
                    || line.starts_with("eggui_control_ops_total "))
        })
        .filter_map(|line| {
            let (_, value) = line.rsplit_once(' ')?;
            let value = value.parse::<f64>().ok()?;
            (value.is_finite() && value >= 0.0).then_some(value.round() as u64)
        })
        .sum()
}

/// Scrape the router process's opt-in loopback metrics listener.
async fn scrape_router_metrics(base: &str) -> Result<String, BenchError> {
    let client = Client::builder()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(5))
        .build()?;
    let response = client.get(format!("{base}/metrics")).send().await?;
    Ok(expect_status(response, StatusCode::OK)
        .await?
        .text()
        .await?)
}

fn setup_retry_delay(headers: &HeaderMap) -> Duration {
    let seconds = headers
        .get("retry-after")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(1)
        .clamp(1, MAX_SETUP_RETRY_AFTER_SECS);
    Duration::from_secs(seconds)
}

async fn expect_status(
    response: HttpResponse,
    expected: StatusCode,
) -> Result<HttpResponse, BenchError> {
    if response.status() != expected {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(io::Error::other(format!(
            "EggUI API returned {status}; expected {expected}: {body}"
        ))
        .into());
    }
    Ok(response)
}

const GIB: u64 = 1024 * 1024 * 1024;
const CORPUS_CHUNK_BYTES: usize = 24 * 1024 * 1024;
const MAX_SETUP_ATTEMPTS: usize = 5;
const MAX_SETUP_RETRY_AFTER_SECS: u64 = 5;
const FIXTURE_CONCURRENCY: usize = 8;
const MAX_PROBE_IN_FLIGHT: usize = 256;
const BENCH_NODE_ID: &str = "eggui-bench-node";
const BENCH_PUBLIC_URL: &str = "https://bench.eggui.test";
const CORPUS_SEED: u64 = 0x4547_4755_4942_454e;

impl BackendFiles {
    fn stage(options: &Options, scratch: &Scratch) -> Result<Self, BenchError> {
        let values = match options.backend_config.as_deref() {
            Some(path) => read_private_settings(path)?,
            None => BTreeMap::new(),
        };
        let mut control_password_file = None;
        if options.control_backend == ControlBackend::Postgres {
            let dsn = values
                .get("EGGUI_CONTROL_DSN")
                .filter(|value| !value.is_empty())
                .ok_or_else(|| invalid_input("private backend config has no EGGUI_CONTROL_DSN"))?;
            if dsn_carries_password(dsn) {
                return Err(invalid_input("Postgres DSN must not contain a password; use EGGUI_CONTROL_PASSWORD in the private config").into());
            }
            let control_env = format!("EGGUI_CONTROL_BACKEND=postgres\nEGGUI_CONTROL_DSN={dsn}\n");
            write_private_file(
                &scratch.config_dir.join("control.env"),
                control_env.as_bytes(),
            )?;
            if let Some(password) = values.get("EGGUI_CONTROL_PASSWORD")
                && !password.is_empty()
            {
                let path = scratch.config_dir.join("control.password");
                write_private_file(&path, password.as_bytes())?;
                control_password_file = Some(path);
            }
        }

        let mut s3_bucket = None;
        let mut s3_region = None;
        let mut s3_endpoint = None;
        let mut s3_credentials_file = None;
        if options.attachment_backend == AttachmentBackend::S3 {
            let bucket = values
                .get("EGGUI_S3_BUCKET")
                .filter(|value| !value.is_empty())
                .ok_or_else(|| invalid_input("private backend config has no EGGUI_S3_BUCKET"))?;
            s3_bucket = Some(bucket.clone());
            s3_region = values
                .get("EGGUI_S3_REGION")
                .cloned()
                .filter(|v| !v.is_empty());
            s3_endpoint = values
                .get("EGGUI_S3_ENDPOINT")
                .cloned()
                .filter(|v| !v.is_empty());
            let access = values.get("EGGUI_S3_ACCESS_KEY").filter(|v| !v.is_empty());
            let secret = values.get("EGGUI_S3_SECRET_KEY").filter(|v| !v.is_empty());
            match (access, secret, values.get("EGGUI_S3_CREDENTIALS_FILE")) {
                (Some(_), None, _) | (None, Some(_), _) => {
                    return Err(invalid_input(
                        "private backend config must provide both S3 access and secret keys",
                    )
                    .into());
                }
                (Some(access), Some(secret), _) => {
                    let path = scratch.config_dir.join("s3.credentials");
                    let contents =
                        format!("access_key_id = {access}\nsecret_access_key = {secret}\n");
                    write_private_file(&path, contents.as_bytes())?;
                    s3_credentials_file = Some(path);
                }
                (None, None, Some(path)) if !path.is_empty() => {
                    let source = PathBuf::from(path);
                    require_private_regular_file(&source)?;
                    let contents = fs::read(&source)?;
                    let target = scratch.config_dir.join("s3.credentials");
                    write_private_file(&target, &contents)?;
                    s3_credentials_file = Some(target);
                }
                (None, None, _) => {}
            }
        }
        Ok(Self {
            attachment_backend: options.attachment_backend,
            control_password_file,
            s3_bucket,
            s3_region,
            s3_endpoint,
            s3_credentials_file,
        })
    }

    fn apply_server_env(&self, command: &mut Command) -> io::Result<()> {
        if let Some(path) = &self.control_password_file {
            let password = fs::read_to_string(path)?;
            command.env("EGGUI_CONTROL_PASSWORD", password.trim_end());
        }
        if self.attachment_backend == AttachmentBackend::S3 {
            if let Some(bucket) = &self.s3_bucket {
                command.env("EGGUI_S3_BUCKET", bucket);
            }
            if let Some(region) = &self.s3_region {
                command.env("EGGUI_S3_REGION", region);
            }
            if let Some(endpoint) = &self.s3_endpoint {
                command.env("EGGUI_S3_ENDPOINT", endpoint);
            }
            if let Some(path) = &self.s3_credentials_file {
                command.env("EGGUI_S3_CREDENTIALS_FILE", path);
            }
        }
        Ok(())
    }

    fn apply_std_env(&self, command: &mut StdCommand) -> io::Result<()> {
        if let Some(path) = &self.control_password_file {
            let password = fs::read_to_string(path)?;
            command.env("EGGUI_CONTROL_PASSWORD", password.trim_end());
        }
        if self.attachment_backend == AttachmentBackend::S3 {
            if let Some(bucket) = &self.s3_bucket {
                command.env("EGGUI_S3_BUCKET", bucket);
            }
            if let Some(region) = &self.s3_region {
                command.env("EGGUI_S3_REGION", region);
            }
            if let Some(endpoint) = &self.s3_endpoint {
                command.env("EGGUI_S3_ENDPOINT", endpoint);
            }
            if let Some(path) = &self.s3_credentials_file {
                command.env("EGGUI_S3_CREDENTIALS_FILE", path);
            }
        }
        Ok(())
    }
}

fn read_private_settings(path: &Path) -> io::Result<BTreeMap<String, String>> {
    require_private_regular_file(path)?;
    let contents = fs::read_to_string(path)?;
    let allowed = [
        "EGGUI_CONTROL_DSN",
        "EGGUI_CONTROL_PASSWORD",
        "EGGUI_S3_BUCKET",
        "EGGUI_S3_REGION",
        "EGGUI_S3_ENDPOINT",
        "EGGUI_S3_ACCESS_KEY",
        "EGGUI_S3_SECRET_KEY",
        "EGGUI_S3_CREDENTIALS_FILE",
    ];
    let mut values = BTreeMap::new();
    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(invalid_input(
                "private backend config contains a malformed line",
            ));
        };
        let key = key.trim();
        if !allowed.contains(&key) {
            return Err(invalid_input(
                "private backend config contains an unsupported key",
            ));
        }
        if values
            .insert(key.to_owned(), value.trim().to_owned())
            .is_some()
        {
            return Err(invalid_input("private backend config repeats a key"));
        }
    }
    Ok(values)
}

fn require_private_regular_file(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(invalid_input(
            "backend secrets must be in a private regular file",
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(invalid_input("backend secret files must have mode 600"));
        }
    }
    Ok(())
}

fn write_private_file(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(contents)?;
    file.sync_all()
}

fn dsn_carries_password(dsn: &str) -> bool {
    let authority = dsn
        .split_once("://")
        .map(|(_, rest)| rest.split('/').next().unwrap_or(""))
        .unwrap_or("");
    let lowercase = dsn.to_ascii_lowercase();
    let password_parameter = lowercase.match_indices("password").any(|(index, _)| {
        let before = lowercase[..index].chars().next_back();
        let key_boundary = before.is_none_or(|character| {
            character.is_ascii_whitespace() || matches!(character, '?' | '&' | ';')
        });
        key_boundary
            && lowercase[index + "password".len()..]
                .trim_start()
                .starts_with('=')
    });
    password_parameter
        || authority
            .rsplit_once('@')
            .is_some_and(|(userinfo, _)| userinfo.contains(':'))
}

fn run_attachment_migration(
    binary: &Path,
    scratch: &Scratch,
    backends: &BackendFiles,
    account_id: &str,
) -> Result<(), BenchError> {
    let mut command = StdCommand::new(binary);
    command
        .arg("attachments")
        .arg("migrate")
        .arg("--account")
        .arg(account_id)
        .arg("--to")
        .arg("s3")
        .arg("--data-dir")
        .arg(&scratch.data_dir)
        .arg("--config-dir")
        .arg(&scratch.config_dir)
        .env_clear()
        .env("HOME", &scratch.home_dir)
        .env("TMPDIR", &scratch.temp_dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    backends.apply_std_env(&mut command)?;
    let status = command.status()?;
    if !status.success() {
        return Err(io::Error::other("product attachment migration to S3 failed; check S3 service availability and the private backend config").into());
    }
    Ok(())
}

fn command_output(program: &str, args: &[&str]) -> Option<String> {
    let output = StdCommand::new(program).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let value = String::from_utf8(output.stdout).ok()?.trim().to_owned();
    (!value.is_empty()).then_some(value)
}

fn host_cpu_model() -> Option<String> {
    #[cfg(target_os = "macos")]
    if let Some(model) = command_output("sysctl", &["-n", "machdep.cpu.brand_string"]) {
        return Some(model);
    }
    if let Ok(contents) = fs::read_to_string("/proc/cpuinfo")
        && let Some(model) = contents.lines().find_map(|line| {
            line.split_once(':')
                .filter(|(key, _)| matches!(key.trim(), "model name" | "Hardware"))
                .map(|(_, value)| value.trim().to_owned())
        })
    {
        return Some(model);
    }
    command_output("sysctl", &["-n", "hw.model"])
}

fn host_ram_bytes() -> Option<u64> {
    #[cfg(target_os = "macos")]
    if let Some(value) = command_output("sysctl", &["-n", "hw.memsize"])
        && let Ok(bytes) = value.parse()
    {
        return Some(bytes);
    }
    fs::read_to_string("/proc/meminfo")
        .ok()?
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once(':')?;
            if key != "MemTotal" {
                return None;
            }
            value
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()
                .map(|kilobytes| kilobytes.saturating_mul(1024))
        })
}

fn host_target_triple() -> Option<String> {
    option_env!("TARGET").map(str::to_owned).or_else(|| {
        command_output("rustc", &["-vV"]).and_then(|info| {
            info.lines()
                .find_map(|line| line.strip_prefix("host: ").map(str::to_owned))
        })
    })
}

fn storage_facts(path: &Path) -> (Option<String>, Option<u64>) {
    let available = StdCommand::new("df")
        .arg("-Pk")
        .arg(path)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .and_then(|text| {
            text.lines().last().and_then(|line| {
                line.split_whitespace()
                    .nth(3)
                    .and_then(|blocks| blocks.parse::<u64>().ok())
                    .map(|blocks| blocks.saturating_mul(1024))
            })
        });
    let storage_type = StdCommand::new("df")
        .arg("-T")
        .arg(path)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .and_then(|text| {
            text.lines()
                .last()
                .and_then(|line| line.split_whitespace().nth(1).map(str::to_owned))
        });
    #[cfg(target_os = "macos")]
    let storage_type = storage_type.or_else(|| macos_storage_type(path));
    (storage_type, available)
}

#[cfg(target_os = "macos")]
fn macos_storage_type(path: &Path) -> Option<String> {
    let info = StdCommand::new("diskutil")
        .arg("info")
        .arg(path)
        .output()
        .ok()?;
    if !info.status.success() {
        return None;
    }
    let info = String::from_utf8(info.stdout).ok()?;
    info.lines().find_map(|line| {
        line.trim()
            .strip_prefix("File System Personality:")
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    })
}

fn host_os_version() -> Option<String> {
    #[cfg(target_os = "macos")]
    if let Some(version) = command_output("sw_vers", &["-productVersion"]) {
        return Some(version);
    }
    command_output("uname", &["-r"])
}

fn corpus_compressibility(counts: &[u64; 256], total: u64) -> Option<f64> {
    if total == 0 {
        return None;
    }
    let entropy = counts
        .iter()
        .filter(|count| **count > 0)
        .map(|count| {
            let probability = *count as f64 / total as f64;
            -probability * probability.log2()
        })
        .sum::<f64>();
    Some((1.0 - entropy / 8.0).clamp(0.0, 1.0))
}

fn generate_corpus_chunk(index: u64, bytes: usize) -> (Vec<u8>, [u64; 256]) {
    let mut state = CORPUS_SEED ^ index.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let mut result = Vec::with_capacity(bytes);
    let mut counts = [0_u64; 256];
    for _ in 0..bytes {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        let value = state.wrapping_mul(0x2545_f491_4f6c_dd1d).rotate_right(17) as u8;
        result.push(value);
        counts[value as usize] += 1;
    }
    (result, counts)
}

async fn create_corpus(api: &ApiClient, bytes: u64) -> Result<CorpusFixture, BenchError> {
    let mut objects = Vec::new();
    let mut counts = [0_u64; 256];
    let mut uploaded = 0_u64;
    let mut index = 0_u64;
    while uploaded < bytes {
        let chunk_bytes = bytes
            .saturating_sub(uploaded)
            .min(CORPUS_CHUNK_BYTES as u64) as usize;
        let (body, chunk_counts) = generate_corpus_chunk(index, chunk_bytes);
        for (total, count) in counts.iter_mut().zip(chunk_counts) {
            *total += count;
        }
        let filename = format!("eggui-bench-corpus-{index:06}.bin");
        let response = api.upload_attachment(&filename, body).await?;
        let recorded_bytes = response.get("bytes").and_then(Value::as_u64).unwrap_or(0);
        if recorded_bytes != chunk_bytes as u64 {
            return Err(
                io::Error::other("attachment API stored a different corpus byte count").into(),
            );
        }
        let attachment_id = response
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| io::Error::other("attachment API response had no id"))?
            .to_owned();
        objects.push(CorpusObject {
            attachment_id,
            bytes: recorded_bytes,
        });
        uploaded = uploaded.saturating_add(recorded_bytes);
        index += 1;
    }
    Ok(CorpusFixture {
        objects,
        bytes: uploaded,
        compressibility_estimate: corpus_compressibility(&counts, uploaded),
    })
}

async fn open_corpus(
    api: &ApiClient,
    corpus: &CorpusFixture,
) -> Result<CorpusOpenReport, BenchError> {
    let mut latencies = Vec::with_capacity(corpus.objects.len());
    let mut returned_bytes = 0_u64;
    let mut failures = 0;
    for object in &corpus.objects {
        let started = Instant::now();
        match api.download_attachment(&object.attachment_id).await {
            Ok(body) => {
                returned_bytes = returned_bytes.saturating_add(body.len() as u64);
                if body.len() as u64 != object.bytes {
                    failures += 1;
                }
            }
            Err(_) => failures += 1,
        }
        latencies.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    Ok(CorpusOpenReport {
        requested_bytes: corpus.bytes,
        returned_bytes,
        requests: corpus.objects.len(),
        failures,
        latency_ms: Percentiles::from_samples(&latencies),
    })
}

fn make_run_metadata(
    options: &Options,
    scratch: &Scratch,
    setup_ms: f64,
    corpus: Option<&CorpusFixture>,
) -> RunMetadata {
    let (storage_type, storage_free_bytes) = storage_facts(&scratch.target);
    RunMetadata {
        build_profile: if cfg!(debug_assertions) { "debug" } else { "release" },
        target_triple: host_target_triple(),
        cpu_model: host_cpu_model(),
        cpu_cores: std::thread::available_parallelism().ok().map(usize::from),
        ram_bytes: host_ram_bytes(),
        os: std::env::consts::OS,
        os_version: host_os_version(),
        storage_type,
        storage_free_bytes,
        stored_accounts: options.stored_accounts,
        active_accounts: options.active_accounts,
        streams: if options.scenario.has_runs() { options.stream_count } else { 0 },
        corpus_bytes: corpus.map_or(0, |corpus| corpus.bytes),
        corpus_compressibility_estimate: corpus.and_then(|corpus| corpus.compressibility_estimate),
        corpus_generation: corpus.map(|_| "deterministic xorshift64* byte stream; fixed seed; 24 MiB chunks uploaded with POST /api/v1/attachments; entropy-based compressibility estimate".to_owned()),
        control_backend: options.control_backend,
        attachment_backend: options.attachment_backend,
        topology: options.topology,
        setup_ms,
    }
}

async fn patch_server_rate_limits(
    admin: &ApiClient,
    payload: Value,
    action: &str,
) -> Result<(), BenchError> {
    if let Err(error) = admin
        .setup_json(
            Method::PATCH,
            "/api/v1/admin/server",
            Some(payload),
            StatusCode::OK,
        )
        .await
    {
        return Err(io::Error::other(format!("failed to {action}: {error}")).into());
    }
    Ok(())
}

async fn run_benchmark(options: Options) -> Result<(), BenchError> {
    let server_binary = sibling_server_binary()?;
    let scratch = Scratch::create()?;
    let backends = BackendFiles::stage(&options, &scratch)?;
    if let Some(free_bytes) = storage_facts(&scratch.target).1
        && options.corpus_bytes > free_bytes
    {
        return Err(
            invalid_input("requested corpus exceeds currently available scratch storage").into(),
        );
    }
    let setup_started = Instant::now();
    let mock = if options.scenario.has_runs() {
        Some(
            start_mock_provider(MockConfig {
                chunk_count: options.chunk_count,
                chunk_interval: Duration::from_millis(options.chunk_interval_ms),
                failure_mode: options.failure_mode,
            })
            .await?,
        )
    } else {
        None
    };
    let content_port = free_loopback_port().await?;
    let content_endpoint = format!("http://127.0.0.1:{content_port}");
    // Both roles read the same widget/preview origin for CSP parity.
    let widget_port = free_loopback_port().await?;
    let (provisioner, provisioner_base) = start_egg_server(
        &scratch,
        &server_binary,
        &backends,
        ServerInstance {
            role: ServerRole::Single,
            port: content_port,
            widget_port,
            router_metrics_port: None,
            data_dir: &scratch.data_dir,
            node_endpoint: Some(&content_endpoint),
        },
    )
    .await?;
    let mut children = vec![provisioner];
    let provisioner_api = ApiClient::new(provisioner_base.clone())?;
    if let Err(error) = wait_until_ready(&provisioner_api, &mut children[0]).await {
        return Err(startup_error(error, options.control_backend, &scratch));
    }
    let admin = ApiClient::new(provisioner_base.clone())?;
    admin
        .setup_json(
            Method::POST,
            "/api/v1/auth/login",
            Some(json!({ "username": "admin", "password": ADMIN_PASSWORD })),
            StatusCode::OK,
        )
        .await?;
    refuse_nonempty_scratch(&admin).await?;

    let current_settings = admin
        .setup_json(Method::GET, "/api/v1/admin/server", None, StatusCode::OK)
        .await
        .map_err(|error| {
            io::Error::other(format!(
                "failed to read original admin server settings: {error}"
            ))
        })?;
    let original_limits = ServerRateLimits::from_settings(&current_settings).map_err(|error| {
        io::Error::other(format!(
            "failed to capture original admin request budgets: {error}"
        ))
    })?;
    patch_server_rate_limits(
        &admin,
        fixture_setup_budget_payload(),
        "raise admin request budgets for fixture setup",
    )
    .await?;

    let tag = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
        % 100_000_000;
    let fixture_setup: Result<(AccountFixture, Vec<String>, Option<CorpusFixture>), BenchError> =
        async {
            let fixture = create_accounts(
                &admin,
                options.stored_accounts,
                options.active_accounts,
                tag,
                options.topology == Topology::Router,
                BENCH_NODE_ID,
            )
            .await?;
            let mut connections = Vec::new();
            if let Some(mock) = mock.as_ref()
                && options.scenario.has_runs()
            {
                let mock_base = format!("http://{}/v1", mock.address());
                for user in &fixture.active_users {
                    login_user(user).await?;
                    connections.push(create_connection(&user.api, &mock_base).await?);
                }
            } else {
                for user in &fixture.active_users {
                    login_user(user).await?;
                }
            }
            let corpus = if options.corpus_bytes > 0 {
                let user = fixture.active_users.first().ok_or_else(|| {
                    invalid_input("a corpus requires at least one active account")
                })?;
                Some(create_corpus(&user.api, options.corpus_bytes).await?)
            } else {
                None
            };
            Ok((fixture, connections, corpus))
        }
        .await;
    let restore_result = patch_server_rate_limits(
        &admin,
        original_limits.restore_request_budgets(),
        "restore original admin request budgets before benchmark measurement",
    )
    .await;
    let (fixture, connections, corpus) = match (fixture_setup, restore_result) {
        (Ok(fixture_setup), Ok(())) => fixture_setup,
        (Err(setup_error), Ok(())) => return Err(setup_error),
        (Ok(_), Err(restore_error)) => return Err(restore_error),
        (Err(setup_error), Err(restore_error)) => {
            return Err(io::Error::other(format!(
                "fixture setup failed: {setup_error}; additionally, {restore_error}"
            ))
            .into());
        }
    };

    let mut final_base = provisioner_base.clone();
    let needs_s3_migration =
        options.attachment_backend == AttachmentBackend::S3 && corpus.is_some();
    let needs_restart = options.topology == Topology::Router || needs_s3_migration;
    let mut router_metrics_base: Option<String> = None;
    if needs_restart {
        stop_server(&mut children[0]).await;
        if needs_s3_migration {
            let corpus_owner = fixture
                .active_users
                .first()
                .ok_or_else(|| invalid_input("S3 fixture migration requires an active account"))?;
            run_attachment_migration(
                &server_binary,
                &scratch,
                &backends,
                &corpus_owner.account_id,
            )?;
        }
        match options.topology {
            Topology::Single => {
                let (server, base) = start_egg_server(
                    &scratch,
                    &server_binary,
                    &backends,
                    ServerInstance {
                        role: ServerRole::Single,
                        port: content_port,
                        widget_port,
                        router_metrics_port: None,
                        data_dir: &scratch.data_dir,
                        node_endpoint: Some(&content_endpoint),
                    },
                )
                .await?;
                children.push(server);
                final_base = base.clone();
                let api = ApiClient::new(base)?;
                if let Err(error) = wait_until_ready(&api, children.last_mut().unwrap()).await {
                    return Err(startup_error(error, options.control_backend, &scratch));
                }
            }
            Topology::Router => {
                let (content, base) = start_egg_server(
                    &scratch,
                    &server_binary,
                    &backends,
                    ServerInstance {
                        role: ServerRole::Content,
                        port: content_port,
                        widget_port,
                        router_metrics_port: None,
                        data_dir: &scratch.data_dir,
                        node_endpoint: Some(&content_endpoint),
                    },
                )
                .await?;
                children.push(content);
                let api = ApiClient::new(base)?;
                if let Err(error) = wait_until_ready(&api, children.last_mut().unwrap()).await {
                    return Err(startup_error(error, options.control_backend, &scratch));
                }
                let router_data = scratch.root.join("router-data");
                fs::create_dir(&router_data)?;
                let router_port = free_loopback_port().await?;
                let router_metrics_port = free_loopback_port().await?;
                let (router, router_base) = start_egg_server(
                    &scratch,
                    &server_binary,
                    &backends,
                    ServerInstance {
                        role: ServerRole::Router,
                        port: router_port,
                        widget_port,
                        router_metrics_port: Some(router_metrics_port),
                        data_dir: &router_data,
                        node_endpoint: None,
                    },
                )
                .await?;
                router_metrics_base = Some(format!("http://127.0.0.1:{router_metrics_port}"));
                children.push(router);
                final_base = router_base.clone();
                let api = ApiClient::new(router_base)?;
                if let Err(error) = wait_until_ready(&api, children.last_mut().unwrap()).await {
                    return Err(startup_error(error, options.control_backend, &scratch));
                }
            }
        }
    }
    let final_origin = final_client_origin(options.topology, &final_base);
    let mut final_admin = admin.at_base(final_base.clone());
    final_admin.origin = final_origin.clone();
    let users = fixture
        .active_users
        .into_iter()
        .map(|mut user| {
            user.api.base = final_base.clone();
            user.api.origin = final_origin.clone();
            user
        })
        .collect::<Vec<_>>();
    let setup_ms = setup_started.elapsed().as_secs_f64() * 1000.0;
    let metrics_before = final_admin
        .text("/api/v1/admin/metrics", StatusCode::OK)
        .await?;
    let router_metrics_before = match router_metrics_base.as_deref() {
        Some(base) => Some(scrape_router_metrics(base).await?),
        None => None,
    };
    let scenario_started = Instant::now();
    let corpus_open = if matches!(
        options.scenario,
        Scenario::Open | Scenario::Stream | Scenario::Replay
    ) {
        match (corpus.as_ref(), users.first()) {
            (Some(corpus), Some(user)) => Some(open_corpus(&user.api, corpus).await?),
            _ => None,
        }
    } else {
        None
    };
    let probe = if options.scenario == Scenario::Probe {
        Some(run_probe(&final_admin, options.probe_requests, options.probe_rps).await?)
    } else {
        None
    };
    let scraper = options
        .scrape_interval_ms
        .map(|interval_ms| start_admin_scrape(final_admin.clone(), interval_ms));
    let timings_result = if options.scenario.has_runs() {
        run_scenario(options.scenario, options.stream_count, users, connections).await
    } else {
        Ok(Vec::new())
    };
    let wall_duration_ms = scenario_started.elapsed().as_secs_f64() * 1000.0;
    let scrape = match scraper {
        Some(scraper) => Some(scraper.stop().await),
        None => None,
    };
    let timings = timings_result?;
    let metrics_after = final_admin
        .text("/api/v1/admin/metrics", StatusCode::OK)
        .await?;
    let router_metrics_after = match router_metrics_base.as_deref() {
        Some(base) => Some(scrape_router_metrics(base).await?),
        None => None,
    };
    let (control_ops_by_process, control_ops_summed) = control_ops_by_process(
        options.topology,
        control_ops_total(&metrics_before),
        control_ops_total(&metrics_after),
        router_metrics_before.as_deref().map(control_ops_total),
        router_metrics_after.as_deref().map(control_ops_total),
    );
    let first_events = timings
        .iter()
        .filter_map(|timing| timing.first_event_ms)
        .collect::<Vec<_>>();
    let intervals = timings
        .iter()
        .flat_map(|timing| timing.inter_event_ms.iter().copied())
        .collect::<Vec<_>>();
    let completions = timings
        .iter()
        .filter_map(|timing| timing.completion_ms)
        .collect::<Vec<_>>();
    let report = Report {
        scenario: options.scenario,
        account_count: options.stored_accounts,
        stream_count: timings.len(),
        wall_duration_ms,
        first_event_ms: Percentiles::from_samples(&first_events),
        inter_event_interval_ms: Percentiles::from_samples(&intervals),
        run_completion_ms: Percentiles::from_samples(&completions),
        peak_rss_bytes: peak_rss_bytes(),
        metrics_before,
        metrics_after,
        control_ops_scope: CONTROL_OPS_SCOPE,
        control_ops_by_process,
        control_ops_summed,
        run_metadata: make_run_metadata(&options, &scratch, setup_ms, corpus.as_ref()),
        probe,
        corpus_open,
        scrape,
    };
    scratch.verify_ownership()?;
    let report_path = scratch.root.join("report.json");
    if !report_path_is_owned(&scratch, &report_path) {
        return Err(invalid_input("refusing to write a report outside owned scratch").into());
    }
    let mut report_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&report_path)?;
    report_file.write_all(&serde_json::to_vec_pretty(&report)?)?;
    report_file.sync_all()?;
    for child in &mut children {
        stop_server(child).await;
    }
    println!("report: {}", report_path.display());
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

fn startup_error(error: BenchError, backend: ControlBackend, scratch: &Scratch) -> BenchError {
    let message = match backend {
        ControlBackend::Postgres => format!(
            "Postgres control backend did not become ready; verify the private backend config and dedicated empty bench database. Scratch log: {}",
            scratch.root.join("server.log").display()
        ),
        ControlBackend::Sqlite => format!("isolated EggUI server did not become ready: {error}"),
    };
    io::Error::other(message).into()
}

fn sibling_server_binary() -> Result<PathBuf, BenchError> {
    let current = std::env::current_exe()?;
    let parent = current
        .parent()
        .ok_or_else(|| invalid_input("cannot resolve the bench executable directory"))?;
    let binary = parent.join(if cfg!(windows) { "eggui.exe" } else { "eggui" });
    if !binary.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!(
                "{} is missing; build the isolated server first with cargo build -p eggui-server --bin eggui",
                binary.display()
            ),
        )
        .into());
    }
    Ok(binary)
}

async fn free_loopback_port() -> io::Result<u16> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    Ok(listener.local_addr()?.port())
}

struct ServerInstance<'a> {
    role: ServerRole,
    port: u16,
    widget_port: u16,
    router_metrics_port: Option<u16>,
    data_dir: &'a Path,
    node_endpoint: Option<&'a str>,
}

async fn start_egg_server(
    scratch: &Scratch,
    binary: &Path,
    backends: &BackendFiles,
    instance: ServerInstance<'_>,
) -> Result<(Child, String), BenchError> {
    scratch.verify_ownership()?;
    if !instance.data_dir.starts_with(&scratch.root) {
        return Err(invalid_input("server data directory is outside owned scratch").into());
    }
    let bind = format!("127.0.0.1:{}", instance.port);
    let base = format!("http://{bind}");
    let log_file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(scratch.root.join("server.log"))?;
    let stdout = log_file.try_clone()?;
    let mut command = Command::new(binary);
    command
        .arg("serve")
        .arg("--bind")
        .arg(&bind)
        .arg("--widget-port")
        .arg(instance.widget_port.to_string())
        .arg("--data-dir")
        .arg(instance.data_dir)
        .arg("--config-dir")
        .arg(&scratch.config_dir)
        .arg("--role")
        .arg(instance.role.as_str())
        .arg("--no-workers")
        .env_clear()
        .env("HOME", &scratch.home_dir)
        .env("TMPDIR", &scratch.temp_dir)
        .env("EGGUI_BOOTSTRAP_ADMIN_PASSWORD", ADMIN_PASSWORD)
        .env("RUST_LOG", "warn")
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(log_file))
        .kill_on_drop(true);
    if let Some(endpoint) = instance.node_endpoint {
        command
            .arg("--node-id")
            .arg(BENCH_NODE_ID)
            .arg("--endpoint")
            .arg(endpoint);
    }
    if !matches!(instance.role, ServerRole::Single) {
        command.env("EGGUI_PUBLIC_URL", BENCH_PUBLIC_URL);
    }
    if let Some(metrics_port) = instance.router_metrics_port {
        command.env(
            "EGGUI_ROUTER_METRICS_ADDR",
            format!("127.0.0.1:{metrics_port}"),
        );
    }
    backends.apply_server_env(&mut command)?;
    let child = command.spawn()?;
    Ok((child, base))
}

async fn wait_until_ready(client: &ApiClient, child: &mut Child) -> Result<(), BenchError> {
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(status) = child.try_wait()? {
            return Err(io::Error::other(format!(
                "isolated EggUI server exited before readiness ({status})"
            ))
            .into());
        }
        if let Ok(response) = client.send_json(Method::GET, "/api/v1/healthz", None).await
            && response.status() == StatusCode::OK
        {
            return Ok(());
        }
        if Instant::now() >= until {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "isolated EggUI server did not become ready within 60 seconds",
            )
            .into());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn stop_server(child: &mut Child) {
    if child.try_wait().ok().flatten().is_none() {
        let _ = child.kill().await;
    }
    let _ = child.wait().await;
}

async fn refuse_nonempty_scratch(admin: &ApiClient) -> Result<(), BenchError> {
    let accounts = admin
        .setup_json(Method::GET, "/api/v1/admin/accounts", None, StatusCode::OK)
        .await?;
    let Some(accounts) = accounts.get("accounts").and_then(Value::as_array) else {
        return Err(io::Error::other("account list response had no accounts array").into());
    };
    let pristine = accounts.len() == 1 && accounts[0].get("username") == Some(&json!("admin"));
    if !pristine {
        return Err(invalid_input(
            "scratch server already contains non-bootstrap accounts; refusing to continue",
        )
        .into());
    }
    Ok(())
}

async fn create_accounts(
    admin: &ApiClient,
    stored_count: usize,
    active_count: usize,
    tag: u128,
    place_accounts: bool,
    node_id: &str,
) -> Result<AccountFixture, BenchError> {
    let mut tasks = JoinSet::new();
    let mut next = 0_usize;
    let mut created = Vec::with_capacity(stored_count);
    while next < stored_count || !tasks.is_empty() {
        while next < stored_count && tasks.len() < FIXTURE_CONCURRENCY {
            let index = next;
            next += 1;
            let admin = admin.clone();
            let username = format!("bench-{tag:08x}-{index}");
            let node_id = node_id.to_owned();
            tasks.spawn(async move {
                let response = admin
                    .setup_json(
                        Method::POST,
                        "/api/v1/admin/accounts",
                        Some(json!({
                            "username": username,
                            "password": INITIAL_USER_PASSWORD,
                            "display_name": format!("Bench {index}"),
                            "role": "user"
                        })),
                        StatusCode::CREATED,
                    )
                    .await?;
                let account_id = response
                    .get("account")
                    .and_then(|account| account.get("id"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| io::Error::other("admin account response had no account id"))?
                    .to_owned();
                if place_accounts {
                    admin
                        .setup_json(
                            Method::POST,
                            &format!("/api/v1/admin/accounts/{account_id}/placement"),
                            Some(json!({ "node_id": node_id, "expected_generation": null })),
                            StatusCode::OK,
                        )
                        .await?;
                }
                Ok::<_, BenchError>((index, account_id, username))
            });
        }
        let result = tasks
            .join_next()
            .await
            .ok_or_else(|| io::Error::other("fixture setup task queue ended unexpectedly"))???;
        created.push(result);
    }
    created.sort_by_key(|(index, _, _)| *index);
    let mut active_users = Vec::with_capacity(active_count);
    for (index, account_id, username) in created.into_iter().take(active_count) {
        let _ = index;
        active_users.push(BenchUser {
            account_id,
            username,
            api: ApiClient::new(admin.base.clone())?,
        });
    }
    Ok(AccountFixture { active_users })
}

async fn login_user(user: &BenchUser) -> Result<(), BenchError> {
    let session = user
        .api
        .setup_json(
            Method::POST,
            "/api/v1/auth/login",
            Some(json!({
                "username": user.username,
                "password": INITIAL_USER_PASSWORD
            })),
            StatusCode::OK,
        )
        .await?;
    if session["account"]["must_change_password"] == true {
        user.api
            .setup_json(
                Method::POST,
                "/api/v1/auth/password",
                Some(json!({
                    "current_password": INITIAL_USER_PASSWORD,
                    "new_password": ROTATED_USER_PASSWORD
                })),
                StatusCode::OK,
            )
            .await?;
    }
    Ok(())
}

async fn create_connection(api: &ApiClient, base_url: &str) -> Result<String, BenchError> {
    let connection = api
        .setup_json(
            Method::POST,
            "/api/v1/connections",
            Some(json!({
                "name": "EggUI bench mock",
                "base_url": base_url,
                "models_url": null,
                "api_key_env": null,
                "api_key": null,
                "clear_credentials": false,
                "clear_models_url": false,
                "send_opencode_session": false
            })),
            StatusCode::CREATED,
        )
        .await?;
    connection
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| io::Error::other("created mock connection response had no id").into())
}

async fn run_probe(
    admin: &ApiClient,
    requests: usize,
    request_rate: usize,
) -> Result<ProbeReport, BenchError> {
    const ROUTES: [&str; 3] = [
        "/api/v1/readyz",
        "/api/v1/admin/accounts",
        "/api/v1/admin/nodes",
    ];
    let scheduled = Instant::now();
    let mut tasks = JoinSet::new();
    let mut samples = Vec::with_capacity(requests);
    for index in 0..requests {
        let offset_ns = (index as u128 * 1_000_000_000_u128 / request_rate as u128)
            .min(u64::MAX as u128) as u64;
        let due = Duration::from_nanos(offset_ns);
        let delay = due.saturating_sub(scheduled.elapsed());
        if !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
        if tasks.len() >= MAX_PROBE_IN_FLIGHT {
            samples.push(
                tasks
                    .join_next()
                    .await
                    .ok_or_else(|| io::Error::other("probe task queue ended unexpectedly"))??,
            );
        }
        let api = admin.clone();
        let path = ROUTES[index % ROUTES.len()].to_owned();
        tasks.spawn(async move {
            let started = Instant::now();
            let mut status = None;
            let mut transport_failure = false;
            match api.send_json(Method::GET, &path, None).await {
                Ok(response) => {
                    status = Some(response.status().as_u16());
                    let mut body = response.bytes_stream();
                    while let Some(chunk) = body.next().await {
                        if chunk.is_err() {
                            transport_failure = true;
                            break;
                        }
                    }
                }
                Err(_) => transport_failure = true,
            }
            ProbeSample {
                path,
                latency_ms: started.elapsed().as_secs_f64() * 1000.0,
                status,
                transport_failure,
            }
        });
    }
    while let Some(result) = tasks.join_next().await {
        samples.push(result?);
    }
    let completed_requests = samples.len();
    let failures = samples
        .iter()
        .filter(|sample| {
            sample.transport_failure
                || sample
                    .status
                    .is_none_or(|status| !(200..300).contains(&status))
        })
        .count();
    let mut grouped: BTreeMap<String, Vec<ProbeSample>> = BTreeMap::new();
    for sample in samples {
        grouped.entry(sample.path.clone()).or_default().push(sample);
    }
    let routes = grouped
        .into_iter()
        .map(|(path, samples)| {
            let http_failures = samples
                .iter()
                .filter(|sample| {
                    sample
                        .status
                        .is_some_and(|status| !(200..300).contains(&status))
                })
                .count();
            let transport_failures = samples
                .iter()
                .filter(|sample| sample.transport_failure || sample.status.is_none())
                .count();
            ProbeRouteReport {
                path,
                requests: samples.len(),
                failures: samples
                    .iter()
                    .filter(|sample| {
                        sample.transport_failure
                            || sample
                                .status
                                .is_none_or(|status| !(200..300).contains(&status))
                    })
                    .count(),
                http_failures,
                transport_failures,
                latency_ms: Percentiles::from_samples(
                    &samples
                        .iter()
                        .map(|sample| sample.latency_ms)
                        .collect::<Vec<_>>(),
                ),
            }
        })
        .collect();
    Ok(ProbeReport {
        request_rate_per_second: request_rate,
        requested_requests: requests,
        completed_requests,
        failures,
        routes,
    })
}

async fn run_scenario(
    scenario: Scenario,
    stream_count: usize,
    users: Vec<BenchUser>,
    connections: Vec<String>,
) -> Result<Vec<RunTiming>, BenchError> {
    if users.is_empty() || users.len() != connections.len() {
        return Err(
            invalid_input("run scenario has no matching bench accounts and connections").into(),
        );
    }
    if scenario.crud() {
        let mut timings = Vec::with_capacity(stream_count);
        for index in 0..stream_count {
            let user_index = index % users.len();
            timings.push(
                execute_run(
                    users[user_index].api.clone(),
                    connections[user_index].clone(),
                    scenario,
                    index,
                )
                .await?,
            );
        }
        return Ok(timings);
    }
    let mut tasks = tokio::task::JoinSet::new();
    for index in 0..stream_count {
        let user_index = index % users.len();
        let api = users[user_index].api.clone();
        let connection = connections[user_index].clone();
        tasks.spawn(async move { execute_run(api, connection, scenario, index).await });
    }
    let mut timings = Vec::with_capacity(stream_count);
    while let Some(result) = tasks.join_next().await {
        timings.push(result??);
    }
    Ok(timings)
}

async fn execute_run(
    api: ApiClient,
    connection_id: String,
    scenario: Scenario,
    index: usize,
) -> Result<RunTiming, BenchError> {
    let conversation = api
        .json(
            Method::POST,
            "/api/v1/conversations",
            Some(json!({})),
            StatusCode::CREATED,
        )
        .await?;
    let conversation_id = conversation
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| io::Error::other("created conversation response had no id"))?
        .to_owned();
    let run_started = Instant::now();
    let run = api
        .json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation_id}/runs"),
            Some(json!({
                "user_content": format!("bench message {index}"),
                "model_connection_id": connection_id,
                "model_id": MOCK_MODEL_ID
            })),
            StatusCode::ACCEPTED,
        )
        .await?;
    let run_id = run
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| io::Error::other("started run response had no id"))?
        .to_owned();
    let timing = consume_run_events(&api, &run_id, run_started).await?;
    if scenario.replays() {
        let replay = api
            .text(
                &format!("/api/v1/runs/{run_id}/events?after=0"),
                StatusCode::OK,
            )
            .await?;
        if !replay.contains("data: ") {
            return Err(io::Error::other("finished run replay returned no SSE events").into());
        }
    }
    if scenario.crud() {
        let messages = api
            .text(
                &format!("/api/v1/conversations/{conversation_id}/messages?limit=100"),
                StatusCode::OK,
            )
            .await?;
        if messages.is_empty() {
            return Err(
                io::Error::other("conversation message read returned an empty body").into(),
            );
        }
        let response = api
            .send_json(
                Method::DELETE,
                &format!("/api/v1/conversations/{conversation_id}"),
                None,
            )
            .await?;
        if response.status() != StatusCode::NO_CONTENT && response.status() != StatusCode::OK {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(io::Error::other(format!(
                "conversation cleanup returned {status}: {body}"
            ))
            .into());
        }
    }
    Ok(timing)
}

async fn consume_run_events(
    api: &ApiClient,
    run_id: &str,
    run_started: Instant,
) -> Result<RunTiming, BenchError> {
    let response = api
        .send_json(
            Method::GET,
            &format!("/api/v1/runs/{run_id}/events?after=0"),
            None,
        )
        .await?;
    let response = expect_status(response, StatusCode::OK).await?;
    if !response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("text/event-stream"))
    {
        return Err(io::Error::other("run events response was not SSE").into());
    }
    let mut body = response.bytes_stream();
    let mut buffer = Vec::new();
    let mut timing = RunTiming::default();
    let mut previous_event_ms = None;
    let mut terminal = false;
    'read: while let Some(chunk) = body.next().await {
        buffer.extend_from_slice(&chunk?);
        while let Some(end) = buffer.windows(2).position(|window| {
            window
                == b"

"
        }) {
            let frame = buffer.drain(..end).collect::<Vec<_>>();
            buffer.drain(..2);
            if record_sse_frame(
                &String::from_utf8_lossy(&frame),
                run_started,
                &mut timing,
                &mut previous_event_ms,
            )? {
                terminal = true;
                break 'read;
            }
        }
    }
    if !terminal && !buffer.is_empty() {
        terminal = record_sse_frame(
            &String::from_utf8_lossy(&buffer),
            run_started,
            &mut timing,
            &mut previous_event_ms,
        )?;
    }
    if !terminal {
        return Err(io::Error::other("run SSE ended without a terminal event").into());
    }
    Ok(timing)
}

fn record_sse_frame(
    frame: &str,
    run_started: Instant,
    timing: &mut RunTiming,
    previous_event_ms: &mut Option<f64>,
) -> Result<bool, BenchError> {
    let data = frame
        .lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .map(str::trim_start)
        .collect::<Vec<_>>();
    if data.is_empty() {
        return Ok(false);
    }
    let payload: Value = serde_json::from_str(&data.join(
        "
",
    ))?;
    if payload == "[DONE]" {
        return Ok(false);
    }
    let elapsed_ms = run_started.elapsed().as_secs_f64() * 1000.0;
    if timing.first_event_ms.is_none() {
        timing.first_event_ms = Some(elapsed_ms);
    }
    if let Some(previous) = *previous_event_ms {
        timing.inter_event_ms.push(elapsed_ms - previous);
    }
    *previous_event_ms = Some(elapsed_ms);
    if is_terminal_event(&payload) {
        timing.completion_ms = Some(elapsed_ms);
        return Ok(true);
    }
    Ok(false)
}

fn is_terminal_event(payload: &Value) -> bool {
    let Some(event) = payload.get("event") else {
        return false;
    };
    if let Some(object) = event.as_object()
        && object.keys().any(|key| is_terminal_name(key))
    {
        return true;
    }
    ["type", "kind", "status"]
        .iter()
        .filter_map(|key| event.get(key).and_then(Value::as_str))
        .any(is_terminal_name)
}

fn is_terminal_name(value: &str) -> bool {
    matches!(
        value.to_ascii_lowercase().as_str(),
        "completed" | "failed" | "cancelled" | "canceled" | "interrupted"
    )
}

fn peak_rss_bytes() -> Option<u64> {
    #[cfg(unix)]
    {
        // SAFETY: zeroed rusage is valid writable output storage for getrusage.
        let mut usage = unsafe { std::mem::zeroed::<libc::rusage>() };
        // SAFETY: the pointer refers to the initialized writable usage structure.
        if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) } != 0 {
            return None;
        }
        let value = usage.ru_maxrss as u64;
        #[cfg(target_os = "macos")]
        {
            Some(value)
        }
        #[cfg(not(target_os = "macos"))]
        {
            Some(value.saturating_mul(1024))
        }
    }
    #[cfg(not(unix))]
    {
        None
    }
}

fn report_path_is_owned(scratch: &Scratch, report_path: &Path) -> bool {
    report_path.starts_with(&scratch.root)
        && report_path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name == "report.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentile_math_uses_nearest_rank_for_a_known_sample() {
        let sample = (1..=100).map(f64::from).collect::<Vec<_>>();
        assert_eq!(percentile(&sample, 0.50), Some(50.0));
        assert_eq!(percentile(&sample, 0.95), Some(95.0));
        assert_eq!(percentile(&sample, 0.99), Some(99.0));
        assert_eq!(percentile(&[], 0.50), None);
    }

    #[tokio::test]
    async fn mock_provider_sends_configured_sse_chunks_and_completion() {
        let provider = start_mock_provider(MockConfig {
            chunk_count: 3,
            chunk_interval: Duration::ZERO,
            failure_mode: false,
        })
        .await
        .unwrap();
        assert!(provider.address().ip().is_loopback());
        assert_ne!(provider.address().port(), 0);
        let response = Client::new()
            .post(format!("http://{}/v1/chat/completions", provider.address()))
            .json(&json!({ "stream": true }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            response
                .headers()
                .get(header::CONTENT_TYPE)
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("text/event-stream")
        );
        let body = response.text().await.unwrap();
        assert_eq!(body.matches("data: ").count(), 5);
        for index in 0..3 {
            assert!(body.contains(&format!("bench-chunk-{index}")));
        }
        assert!(body.contains(r#""finish_reason":"stop""#));
        assert!(body.contains("data: [DONE]"));
    }

    #[tokio::test]
    async fn mock_provider_failure_mode_returns_service_unavailable() {
        let provider = start_mock_provider(MockConfig {
            chunk_count: 2,
            chunk_interval: Duration::ZERO,
            failure_mode: true,
        })
        .await
        .unwrap();
        let response = Client::new()
            .post(format!("http://{}/v1/chat/completions", provider.address()))
            .json(&json!({ "stream": true }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body: Value = response.json().await.unwrap();
        assert_eq!(body["error"]["message"], "configured bench mock failure");
    }

    #[test]
    fn control_ops_sum_only_the_counted_family_series() {
        let metrics = "# HELP eggui_control_ops_total help\n# TYPE eggui_control_ops_total counter\neggui_control_ops_total{op=\"account_read\"} 2\neggui_control_ops_total{op=\"session_lookup\"} 3\neggui_store_ops_total{op=\"event_append\"} 100\n";
        assert_eq!(control_ops_total(metrics), 5);
        assert_eq!(control_ops_total(""), 0);
    }

    #[test]
    fn router_topology_report_keeps_processes_separate_and_sums_measured_counts() {
        let (by_process, summed) =
            control_ops_by_process(Topology::Router, 10, 16, Some(3), Some(8));
        assert_eq!(by_process.content_node, ControlOpsSample::measured(10, 16));
        assert_eq!(by_process.router, ControlOpsSample::measured(3, 8));
        assert_eq!(summed, ControlOpsTotals::measured(13, 24));
    }

    #[test]
    fn router_topology_report_never_invents_an_unmeasured_or_overflowing_total() {
        let (by_process, summed) = control_ops_by_process(Topology::Router, 10, 16, None, None);
        assert_eq!(by_process.router, ControlOpsSample::unmeasured());
        assert_eq!(summed, ControlOpsTotals::unmeasured());

        let (by_process, summed) =
            control_ops_by_process(Topology::Router, u64::MAX, u64::MAX, Some(1), Some(1));
        assert_eq!(by_process.router, ControlOpsSample::measured(1, 1));
        assert_eq!(summed, ControlOpsTotals::unmeasured());
    }

    #[test]
    fn single_node_report_does_not_claim_a_router_process() {
        let (by_process, summed) =
            control_ops_by_process(Topology::Single, 10, 16, Some(3), Some(8));
        assert_eq!(by_process.content_node, ControlOpsSample::measured(10, 16));
        assert_eq!(by_process.router, ControlOpsSample::unmeasured());
        assert_eq!(summed, ControlOpsTotals::measured(10, 16));
    }

    #[test]
    fn report_json_has_the_frozen_required_shape() {
        let report = Report {
            scenario: Scenario::Replay,
            account_count: 3,
            stream_count: 2,
            wall_duration_ms: 12.5,
            first_event_ms: Percentiles::from_samples(&[1.0, 2.0]),
            inter_event_interval_ms: Percentiles::from_samples(&[]),
            run_completion_ms: Percentiles::from_samples(&[3.0, 4.0]),
            peak_rss_bytes: Some(1024),
            metrics_before: "before".into(),
            metrics_after: "after".into(),
            control_ops_scope: CONTROL_OPS_SCOPE,
            control_ops_by_process: ControlOpsByProcess {
                content_node: ControlOpsSample::measured(1, 2),
                router: ControlOpsSample::unmeasured(),
            },
            control_ops_summed: ControlOpsTotals::measured(1, 2),
            run_metadata: RunMetadata {
                build_profile: "release",
                target_triple: None,
                cpu_model: None,
                cpu_cores: None,
                ram_bytes: None,
                os: "test",
                os_version: None,
                storage_type: None,
                storage_free_bytes: None,
                stored_accounts: 3,
                active_accounts: 3,
                streams: 2,
                corpus_bytes: 0,
                corpus_compressibility_estimate: None,
                corpus_generation: None,
                control_backend: ControlBackend::Sqlite,
                attachment_backend: AttachmentBackend::Local,
                topology: Topology::Single,
                setup_ms: 1.0,
            },
            probe: None,
            corpus_open: None,
            scrape: None,
        };
        let value = serde_json::to_value(report).unwrap();
        for key in [
            "scenario",
            "account_count",
            "stream_count",
            "wall_duration_ms",
            "first_event_ms",
            "inter_event_interval_ms",
            "run_completion_ms",
            "peak_rss_bytes",
            "metrics_before",
            "metrics_after",
        ] {
            assert!(value.get(key).is_some(), "missing report key {key}");
        }
        assert_eq!(value["scenario"], "replay");
        assert_eq!(value["first_event_ms"]["p50"], 1.0);
        assert_eq!(value["inter_event_interval_ms"]["p99"], Value::Null);
        assert_eq!(value["metrics_before"], "before");
        assert_eq!(value["control_ops_scope"], "eight_closed_families");
        assert_eq!(value["control_ops_by_process"]["content_node"]["before"], 1);
        assert_eq!(value["control_ops_by_process"]["router"]["measured"], false);
        assert_eq!(value["control_ops_summed"]["after"], 2);
        assert_eq!(value["run_metadata"]["stored_accounts"], 3);
        assert!(value.get("probe").is_none());
        assert!(value.get("corpus_open").is_none());
        assert!(value.get("scrape").is_none());
    }

    #[test]
    fn scrape_report_serializes_interval_counts_and_percentiles() {
        let value = serde_json::to_value(ScrapeReport {
            interval_ms: 25,
            requests: 4,
            failures: 1,
            latency_ms: Percentiles::from_samples(&[1.0, 2.0, 3.0, 4.0]),
        })
        .unwrap();
        assert_eq!(value["interval_ms"], 25);
        assert_eq!(value["requests"], 4);
        assert_eq!(value["failures"], 1);
        assert_eq!(value["latency_ms"]["p50"], 2.0);
        assert_eq!(value["latency_ms"]["p95"], 4.0);
        assert_eq!(value["latency_ms"]["p99"], 4.0);
    }

    #[test]
    fn fixture_budget_payload_uses_maxima_and_restores_saved_limits() {
        let original = ServerRateLimits::from_settings(&json!({
            "account_requests_per_minute": 1200,
            "account_burst": 90,
            "address_requests_per_minute": 1800,
            "address_burst": 100,
            "max_sse_streams_per_account": 12
        }))
        .unwrap();
        assert_eq!(original._max_sse_streams_per_account, 12);
        assert_eq!(
            fixture_setup_budget_payload(),
            json!({
                "account_requests_per_minute": 60000,
                "account_burst": 10000,
                "address_requests_per_minute": 60000,
                "address_burst": 10000
            })
        );
        assert_eq!(
            original.restore_request_budgets(),
            json!({
                "account_requests_per_minute": 1200,
                "account_burst": 90,
                "address_requests_per_minute": 1800,
                "address_burst": 100
            })
        );
        assert!(
            ServerRateLimits::from_settings(&json!({
                "account_requests_per_minute": 1200
            }))
            .is_err()
        );
    }

    #[test]
    fn setup_retry_after_is_numeric_and_bounded() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "retry-after",
            reqwest::header::HeaderValue::from_static("3"),
        );
        assert_eq!(setup_retry_delay(&headers), Duration::from_secs(3));
        headers.insert(
            "retry-after",
            reqwest::header::HeaderValue::from_static("99"),
        );
        assert_eq!(
            setup_retry_delay(&headers),
            Duration::from_secs(MAX_SETUP_RETRY_AFTER_SECS)
        );
        headers.insert(
            "retry-after",
            reqwest::header::HeaderValue::from_static("unknown"),
        );
        assert_eq!(setup_retry_delay(&headers), Duration::from_secs(1));
    }

    #[test]
    fn report_schema_exposes_every_report_field() {
        let schema = report_schema();
        let required = schema["required"].as_array().unwrap();
        for key in [
            "scenario",
            "account_count",
            "stream_count",
            "wall_duration_ms",
            "first_event_ms",
            "inter_event_interval_ms",
            "run_completion_ms",
            "peak_rss_bytes",
            "metrics_before",
            "metrics_after",
        ] {
            assert!(required.iter().any(|value| value == key));
        }
        for key in [
            "run_metadata",
            "probe",
            "corpus_open",
            "scrape",
            "control_ops_scope",
            "control_ops_by_process",
            "control_ops_summed",
        ] {
            assert!(
                schema["properties"].get(key).is_some(),
                "missing schema property {key}"
            );
            assert!(
                !required.iter().any(|value| value == key),
                "new field {key} must remain optional for old reports"
            );
        }
        assert_eq!(
            schema["properties"]["control_ops_scope"]["enum"][0],
            "eight_closed_families"
        );
        assert_eq!(
            schema["properties"]["control_ops_by_process"]["properties"]["content_node"]["properties"]
                ["before"]["type"][0],
            "integer"
        );
        assert_eq!(
            schema["properties"]["probe"]["properties"]["routes"]["type"],
            "array"
        );
        assert!(schema["properties"]["corpus_open"]["required"].is_array());
        let scrape = &schema["properties"]["scrape"];
        assert_eq!(scrape["properties"]["interval_ms"]["minimum"], 1);
        assert_eq!(scrape["properties"]["interval_ms"]["maximum"], 60000);
        assert_eq!(
            scrape["properties"]["latency_ms"]["required"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
    }

    #[test]
    fn scrape_interval_is_bounded_and_requires_a_run_scenario() {
        let Action::Run(options) = parse_args(
            ["crud", "--scrape-interval-ms", "60000"]
                .into_iter()
                .map(str::to_owned),
        )
        .unwrap() else {
            panic!("expected crud scenario action");
        };
        assert_eq!(options.scrape_interval_ms, Some(60_000));

        for args in [
            vec!["stream", "--scrape-interval-ms", "0"],
            vec!["stream", "--scrape-interval-ms", "60001"],
            vec!["idle", "--scrape-interval-ms", "10"],
            vec!["open", "--scrape-interval-ms", "10"],
            vec!["probe", "--scrape-interval-ms", "10"],
        ] {
            assert!(
                parse_args(args.into_iter().map(str::to_owned)).is_err(),
                "expected invalid scrape arguments"
            );
        }
    }

    #[tokio::test]
    async fn admin_scraper_counts_request_errors_without_aborting() {
        let admin = ApiClient::new("http://127.0.0.1:0".to_owned()).unwrap();
        let scraper = start_admin_scrape(admin, 1);
        tokio::time::sleep(Duration::from_millis(20)).await;
        let report = scraper.stop().await;
        assert!(report.requests > 0);
        assert_eq!(report.failures, report.requests);
        assert_eq!(report.interval_ms, 1);
        assert!(report.latency_ms.p50.is_some());
    }

    #[test]
    fn dry_run_and_scenario_parsing_do_not_need_a_server() {
        let Action::Run(options) = parse_args(
            ["stream", "--dry-run", "--accounts", "4", "--streams", "7"]
                .into_iter()
                .map(str::to_owned),
        )
        .unwrap() else {
            panic!("expected scenario action");
        };
        assert!(options.dry_run);
        assert_eq!(options.scrape_interval_ms, None);
        assert_eq!(options.stored_accounts, 4);
        assert_eq!(options.active_accounts, 4);
        assert_eq!(options.stream_count, 7);
    }

    #[test]
    fn stored_accounts_are_separate_from_bounded_active_accounts() {
        let Action::Run(idle) = parse_args(
            ["idle", "--dry-run", "--stored-accounts", "10000"]
                .into_iter()
                .map(str::to_owned),
        )
        .unwrap() else {
            panic!("expected idle scenario action");
        };
        assert_eq!(idle.stored_accounts, 10_000);
        assert_eq!(idle.active_accounts, 0);

        let Action::Run(stream) = parse_args(
            [
                "stream",
                "--dry-run",
                "--stored-accounts",
                "10000",
                "--streams",
                "50",
            ]
            .into_iter()
            .map(str::to_owned),
        )
        .unwrap() else {
            panic!("expected stream scenario action");
        };
        assert_eq!(stream.active_accounts, 50);
        assert_eq!(stream.corpus_bytes, GIB);
        assert!(
            parse_args(
                ["stream", "--corpus-bytes", "1024"]
                    .into_iter()
                    .map(str::to_owned),
            )
            .is_err()
        );

        let Action::Run(probe) = parse_args(
            [
                "probe",
                "--dry-run",
                "--attachment-backend",
                "s3",
                "--backend-config",
                "private.env",
            ]
            .into_iter()
            .map(str::to_owned),
        )
        .unwrap() else {
            panic!("expected probe scenario action");
        };
        assert_eq!(probe.active_accounts, 0);
        assert_eq!(probe.corpus_bytes, 0);
    }

    #[test]
    fn router_topology_requires_shared_postgres_and_private_config() {
        assert!(
            parse_args(
                ["idle", "--topology", "router"]
                    .into_iter()
                    .map(str::to_owned),
            )
            .is_err()
        );
        assert!(
            parse_args(
                [
                    "idle",
                    "--topology",
                    "router",
                    "--control-backend",
                    "postgres"
                ]
                .into_iter()
                .map(str::to_owned),
            )
            .is_err()
        );
        assert!(
            parse_args(
                [
                    "idle",
                    "--topology",
                    "router",
                    "--control-backend",
                    "postgres",
                    "--backend-config",
                    "private.env",
                ]
                .into_iter()
                .map(str::to_owned),
            )
            .is_ok()
        );
    }

    #[test]
    fn router_topology_uses_one_shared_public_origin_for_both_roles() {
        assert_eq!(
            final_client_origin(Topology::Router, "http://127.0.0.1:4100"),
            BENCH_PUBLIC_URL
        );
        assert_eq!(
            final_client_origin(Topology::Single, "http://127.0.0.1:4100"),
            "http://127.0.0.1:4100"
        );
        let client = ApiClient::new("https://bench.eggui.test".into()).unwrap();
        assert_eq!(client.origin, BENCH_PUBLIC_URL);
    }

    #[test]
    fn postgres_passwords_are_rejected_in_uri_and_keyword_forms() {
        assert!(dsn_carries_password(
            "postgres://bench:secret@localhost/control"
        ));
        assert!(dsn_carries_password(
            "host=localhost dbname=control PASSWORD = secret"
        ));
        assert!(!dsn_carries_password("postgres://bench@localhost/control"));
    }

    #[test]
    fn generated_corpus_chunks_are_reproducible() {
        let first = generate_corpus_chunk(3, 256);
        let second = generate_corpus_chunk(3, 256);
        assert_eq!(first, second);
        assert_eq!(first.0.len(), 256);
        assert_eq!(first.1.iter().sum::<u64>(), 256);
    }

    #[test]
    fn report_is_restricted_to_owned_scratch_path() {
        let scratch = Scratch {
            root: PathBuf::from("/workspace/target/bench-test"),
            target: PathBuf::from("/workspace/target"),
            data_dir: PathBuf::from("/workspace/target/bench-test/data"),
            config_dir: PathBuf::from("/workspace/target/bench-test/config"),
            home_dir: PathBuf::from("/workspace/target/bench-test/home"),
            temp_dir: PathBuf::from("/workspace/target/bench-test/tmp"),
        };
        assert!(report_path_is_owned(
            &scratch,
            Path::new("/workspace/target/bench-test/report.json")
        ));
        assert!(!report_path_is_owned(
            &scratch,
            Path::new("/workspace/report.json")
        ));
    }
}
