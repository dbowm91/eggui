use std::{
    error::Error,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    process::Stdio,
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
    task::JoinHandle,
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
enum Scenario {
    Idle,
    Stream,
    Replay,
    Crud,
}

impl Scenario {
    fn from_str(value: &str) -> Option<Self> {
        match value {
            "idle" => Some(Self::Idle),
            "stream" => Some(Self::Stream),
            "replay" => Some(Self::Replay),
            "crud" => Some(Self::Crud),
            _ => None,
        }
    }

    fn has_runs(self) -> bool {
        !matches!(self, Self::Idle)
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
    account_count: usize,
    stream_count: usize,
    chunk_count: usize,
    chunk_interval_ms: u64,
    failure_mode: bool,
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
    cookie: Arc<Mutex<Option<String>>>,
}

struct BenchUser {
    username: String,
    api: ApiClient,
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
                "account_count": options.account_count,
                "stream_count": stream_count,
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
    let scenario = Scenario::from_str(&args[0])
        .ok_or_else(|| invalid_input("expected idle, stream, replay, crud, or report-schema"))?;
    let mut options = Options {
        scenario,
        dry_run: false,
        account_count: 3,
        stream_count: 2,
        chunk_count: 5,
        chunk_interval_ms: 5,
        failure_mode: false,
    };
    let mut index = 1;
    while index < args.len() {
        match args[index].as_str() {
            "--dry-run" => options.dry_run = true,
            "--failure-mode" => options.failure_mode = true,
            "--accounts" => {
                index += 1;
                options.account_count = parse_number(&args, index, "--accounts")?;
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
            flag => {
                return Err(invalid_input(&format!("unknown option: {flag}")));
            }
        }
        index += 1;
    }
    if !(1..=1000).contains(&options.account_count) {
        return Err(invalid_input("--accounts must be between 1 and 1000"));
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
  eggui-bench <idle|stream|replay|crud> [--accounts N] [--streams N] [--chunks N] [--chunk-interval-ms N] [--failure-mode] [--dry-run]
  eggui-bench report-schema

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
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "type": "object",
        "required": [
            "scenario", "account_count", "stream_count", "wall_duration_ms",
            "first_event_ms", "inter_event_interval_ms", "run_completion_ms",
            "peak_rss_bytes", "metrics_before", "metrics_after"
        ],
        "properties": {
            "scenario": { "enum": ["idle", "stream", "replay", "crud"] },
            "account_count": { "type": "integer", "minimum": 0 },
            "stream_count": { "type": "integer", "minimum": 0 },
            "wall_duration_ms": { "type": "number", "minimum": 0 },
            "first_event_ms": percentiles,
            "inter_event_interval_ms": percentiles,
            "run_completion_ms": percentiles,
            "peak_rss_bytes": { "type": ["integer", "null"], "minimum": 0 },
            "metrics_before": { "type": "string" },
            "metrics_after": { "type": "string" }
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
            base,
            cookie: Arc::new(Mutex::new(None)),
        })
    }

    fn request(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        let mut request = self
            .client
            .request(method.clone(), format!("{}{path}", self.base));
        if method != Method::GET {
            request = request.header(header::ORIGIN, &self.base);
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

    async fn text(&self, path: &str, expected: StatusCode) -> Result<String, BenchError> {
        let response = self.send_json(Method::GET, path, None).await?;
        Ok(expect_status(response, expected).await?.text().await?)
    }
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

async fn run_benchmark(options: Options) -> Result<(), BenchError> {
    let server_binary = sibling_server_binary()?;
    let scratch = Scratch::create()?;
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
    let (mut child, base) = start_egg_server(&scratch, &server_binary).await?;
    let admin = ApiClient::new(base.clone())?;
    wait_until_ready(&admin, &mut child).await?;
    admin
        .json(
            Method::POST,
            "/api/v1/auth/login",
            Some(json!({ "username": "admin", "password": ADMIN_PASSWORD })),
            StatusCode::OK,
        )
        .await?;
    refuse_nonempty_scratch(&admin).await?;
    let metrics_before = admin.text("/api/v1/admin/metrics", StatusCode::OK).await?;

    let started = Instant::now();
    let tag = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
        % 100_000_000;
    let mut users = create_accounts(&admin, options.account_count, tag).await?;
    let mut connections = Vec::new();
    if let Some(mock) = mock.as_ref() {
        let mock_base = format!("http://{}/v1", mock.address());
        for user in &mut users {
            login_user(user).await?;
            connections.push(create_connection(&user.api, &mock_base).await?);
        }
    }
    let timings = if options.scenario.has_runs() {
        run_scenario(options.scenario, options.stream_count, users, connections).await?
    } else {
        Vec::new()
    };
    let metrics_after = admin.text("/api/v1/admin/metrics", StatusCode::OK).await?;
    let wall_duration_ms = started.elapsed().as_secs_f64() * 1000.0;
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
        account_count: options.account_count,
        stream_count: timings.len(),
        wall_duration_ms,
        first_event_ms: Percentiles::from_samples(&first_events),
        inter_event_interval_ms: Percentiles::from_samples(&intervals),
        run_completion_ms: Percentiles::from_samples(&completions),
        peak_rss_bytes: peak_rss_bytes(),
        metrics_before,
        metrics_after,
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
    stop_server(&mut child).await;
    println!("report: {}", report_path.display());
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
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

async fn start_egg_server(scratch: &Scratch, binary: &Path) -> Result<(Child, String), BenchError> {
    scratch.verify_ownership()?;
    let port = free_loopback_port().await?;
    let widget_port = free_loopback_port().await?;
    let bind = format!("127.0.0.1:{port}");
    let base = format!("http://{bind}");
    let log_file = File::create(scratch.root.join("server.log"))?;
    let stdout = log_file.try_clone()?;
    let mut child = Command::new(binary)
        .arg("serve")
        .arg("--bind")
        .arg(&bind)
        .arg("--widget-port")
        .arg(widget_port.to_string())
        .arg("--data-dir")
        .arg(&scratch.data_dir)
        .arg("--config-dir")
        .arg(&scratch.config_dir)
        .env_clear()
        .env("HOME", &scratch.home_dir)
        .env("TMPDIR", &scratch.temp_dir)
        .env("EGGUI_BOOTSTRAP_ADMIN_PASSWORD", ADMIN_PASSWORD)
        .env("RUST_LOG", "warn")
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(log_file))
        .kill_on_drop(true)
        .spawn()?;
    let client = ApiClient::new(base.clone())?;
    if let Err(error) = wait_until_ready(&client, &mut child).await {
        stop_server(&mut child).await;
        return Err(error);
    }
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
        .json(Method::GET, "/api/v1/admin/accounts", None, StatusCode::OK)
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
    account_count: usize,
    tag: u128,
) -> Result<Vec<BenchUser>, BenchError> {
    let mut users = Vec::with_capacity(account_count);
    for index in 0..account_count {
        let username = format!("bench-{tag:08x}-{index}");
        admin
            .json(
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
        users.push(BenchUser {
            username,
            api: ApiClient::new(admin.base.clone())?,
        });
    }
    Ok(users)
}

async fn login_user(user: &BenchUser) -> Result<(), BenchError> {
    let session = user
        .api
        .json(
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
            .json(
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
        .json(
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
        assert_eq!(options.account_count, 4);
        assert_eq!(options.stream_count, 7);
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
