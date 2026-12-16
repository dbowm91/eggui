//! H006: bounded, process-local capacity metrics.
//!
//! Every family has a closed label set: a label type is an enum, its variants
//! are the only values the registry can hold, and the storage is a fixed array.
//! A scrape therefore cannot grow a label map, and no account id, run id,
//! conversation id, model id, URL or prompt text can reach an exposition line.
//!
//! Observation is a relaxed atomic operation. It takes no lock, allocates
//! nothing and never awaits, so it cannot block a request or change a run's
//! outcome. Counters are process-local and reset on restart; the plans that
//! read them record that a restart resets the window.
//!
//! This module lives in `eggui-core` rather than `eggui-server` because
//! `eggui-store` records the store families and cannot depend on the server.
//! `eggui-core` is the one crate both already depend on.

use std::marker::PhantomData;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

/// The fixed duration buckets, in milliseconds. Rendering adds `+Inf`.
pub const DURATION_BUCKETS_MS: [f64; 13] = [
    1.0, 2.0, 5.0, 10.0, 25.0, 50.0, 100.0, 250.0, 500.0, 1000.0, 2500.0, 5000.0, 10_000.0,
];

/// A closed label set. The variants of the implementing enum are the only
/// values a family can hold.
pub trait Label: Copy + 'static {
    /// Every value, in index order.
    const ALL: &'static [Self];
    /// The position of this value in `Self::ALL`.
    fn index(self) -> usize;
    /// The value as it appears in an exposition line.
    fn label(self) -> &'static str;
}

/// The closed set of store operations that carry their own label.
///
/// The hot methods name themselves; every other operation is `other`. Adding
/// a variant is a metrics-contract change, not an incidental edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StoreOp {
    EventAppend,
    EventsAfter,
    RunRead,
    ConversationList,
    MessageInsert,
    AttachmentMetadata,
    Other,
}

impl StoreOp {
    pub const ALL: [Self; 7] = [
        Self::EventAppend,
        Self::EventsAfter,
        Self::RunRead,
        Self::ConversationList,
        Self::MessageInsert,
        Self::AttachmentMetadata,
        Self::Other,
    ];
}

impl Label for StoreOp {
    const ALL: &'static [Self] = &StoreOp::ALL;
    fn index(self) -> usize {
        match self {
            Self::EventAppend => 0,
            Self::EventsAfter => 1,
            Self::RunRead => 2,
            Self::ConversationList => 3,
            Self::MessageInsert => 4,
            Self::AttachmentMetadata => 5,
            Self::Other => 6,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::EventAppend => "event_append",
            Self::EventsAfter => "events_after",
            Self::RunRead => "run_read",
            Self::ConversationList => "conversation_list",
            Self::MessageInsert => "message_insert",
            Self::AttachmentMetadata => "attachment_metadata",
            Self::Other => "other",
        }
    }
}

/// The closed set of control-plane calls counted at the ControlStore boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ControlOp {
    SessionLookup,
    AccountRead,
    PermissionsRead,
    PlacementRead,
    RateCharge,
    SessionTouch,
    NodeRead,
    WorkQueue,
}

impl ControlOp {
    pub const ALL: [Self; 8] = [
        Self::SessionLookup,
        Self::AccountRead,
        Self::PermissionsRead,
        Self::PlacementRead,
        Self::RateCharge,
        Self::SessionTouch,
        Self::NodeRead,
        Self::WorkQueue,
    ];
}

impl Label for ControlOp {
    const ALL: &'static [Self] = &ControlOp::ALL;
    fn index(self) -> usize {
        match self {
            Self::SessionLookup => 0,
            Self::AccountRead => 1,
            Self::PermissionsRead => 2,
            Self::PlacementRead => 3,
            Self::RateCharge => 4,
            Self::SessionTouch => 5,
            Self::NodeRead => 6,
            Self::WorkQueue => 7,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::SessionLookup => "session_lookup",
            Self::AccountRead => "account_read",
            Self::PermissionsRead => "permissions_read",
            Self::PlacementRead => "placement_read",
            Self::RateCharge => "rate_charge",
            Self::SessionTouch => "session_touch",
            Self::NodeRead => "node_read",
            Self::WorkQueue => "work_queue",
        }
    }
}

/// The closed set of background worker loops. H009 reuses these names for the
/// control-plane schedule kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScheduleLoop {
    Tasks,
    Bots,
    Maintenance,
    Library,
    Memory,
    Coding,
}

impl ScheduleLoop {
    pub const ALL: [Self; 6] = [
        Self::Tasks,
        Self::Bots,
        Self::Maintenance,
        Self::Library,
        Self::Memory,
        Self::Coding,
    ];
}

impl Label for ScheduleLoop {
    const ALL: &'static [Self] = &ScheduleLoop::ALL;
    fn index(self) -> usize {
        match self {
            Self::Tasks => 0,
            Self::Bots => 1,
            Self::Maintenance => 2,
            Self::Library => 3,
            Self::Memory => 4,
            Self::Coding => 5,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Tasks => "tasks",
            Self::Bots => "bots",
            Self::Maintenance => "maintenance",
            Self::Library => "library",
            Self::Memory => "memory",
            Self::Coding => "coding",
        }
    }
}

/// The closed set of provider outcomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProviderOutcome {
    Success,
    Error,
    Cancelled,
}

impl ProviderOutcome {
    pub const ALL: [Self; 3] = [Self::Success, Self::Error, Self::Cancelled];
}

impl Label for ProviderOutcome {
    const ALL: &'static [Self] = &ProviderOutcome::ALL;
    fn index(self) -> usize {
        match self {
            Self::Success => 0,
            Self::Error => 1,
            Self::Cancelled => 2,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Error => "error",
            Self::Cancelled => "cancelled",
        }
    }
}

/// Escape a label value or help string for the text exposition format.
fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '\\' => out.push_str(r#"\\"#),
            '"' => out.push_str(r#"\""#),
            '\n' => out.push_str(r#"\n"#),
            other => out.push(other),
        }
    }
    out
}

fn write_meta(out: &mut String, name: &str, help: &str, kind: &str) {
    out.push_str("# HELP ");
    out.push_str(name);
    out.push(' ');
    out.push_str(&escape(help));
    out.push('\n');
    out.push_str("# TYPE ");
    out.push_str(name);
    out.push(' ');
    out.push_str(kind);
    out.push('\n');
}

/// An unlabelled monotonically increasing counter.
pub struct Counter {
    name: &'static str,
    help: &'static str,
    value: AtomicU64,
}

impl Counter {
    pub fn new(name: &'static str, help: &'static str) -> Self {
        Self {
            name,
            help,
            value: AtomicU64::new(0),
        }
    }

    /// Add `delta`. Never takes a lock and never allocates.
    pub fn add(&self, delta: u64) {
        self.value.fetch_add(delta, Ordering::Relaxed);
    }

    pub fn inc(&self) {
        self.add(1);
    }

    pub fn value(&self) -> u64 {
        self.value.load(Ordering::Relaxed)
    }

    pub fn render(&self, out: &mut String) {
        write_meta(out, self.name, self.help, "counter");
        out.push_str(self.name);
        out.push(' ');
        out.push_str(&self.value().to_string());
        out.push('\n');
    }
}

/// A counter over a closed label set.
pub struct CounterVec<L: Label> {
    name: &'static str,
    help: &'static str,
    label_name: &'static str,
    values: Vec<AtomicU64>,
    marker: PhantomData<L>,
}

impl<L: Label> CounterVec<L> {
    pub fn new(name: &'static str, help: &'static str, label_name: &'static str) -> Self {
        Self {
            name,
            help,
            label_name,
            values: L::ALL.iter().map(|_| AtomicU64::new(0)).collect(),
            marker: PhantomData,
        }
    }

    pub fn add(&self, label: L, delta: u64) {
        if let Some(cell) = self.values.get(label.index()) {
            cell.fetch_add(delta, Ordering::Relaxed);
        }
    }

    pub fn inc(&self, label: L) {
        self.add(label, 1);
    }

    pub fn get(&self, label: L) -> u64 {
        self.values
            .get(label.index())
            .map(|cell| cell.load(Ordering::Relaxed))
            .unwrap_or(0)
    }

    /// Every value in index order, for tests and for a bounded snapshot.
    pub fn all(&self) -> Vec<(L, u64)> {
        L::ALL
            .iter()
            .map(|label| (*label, self.get(*label)))
            .collect()
    }

    pub fn render(&self, out: &mut String) {
        write_meta(out, self.name, self.help, "counter");
        for label in L::ALL {
            out.push_str(self.name);
            out.push('{');
            out.push_str(self.label_name);
            out.push_str(r#"=""#);
            out.push_str(&escape(label.label()));
            out.push_str(r#""} "#);
            out.push_str(&self.get(*label).to_string());
            out.push('\n');
        }
    }
}

/// An unlabelled gauge.
pub struct Gauge {
    name: &'static str,
    help: &'static str,
    value: AtomicI64,
}

impl Gauge {
    pub fn new(name: &'static str, help: &'static str) -> Self {
        Self {
            name,
            help,
            value: AtomicI64::new(0),
        }
    }

    pub fn set(&self, value: i64) {
        self.value.store(value, Ordering::Relaxed);
    }

    pub fn get(&self) -> i64 {
        self.value.load(Ordering::Relaxed)
    }

    pub fn inc(&self) {
        self.value.fetch_add(1, Ordering::Relaxed);
    }

    pub fn dec(&self) {
        self.value.fetch_sub(1, Ordering::Relaxed);
    }

    pub fn render(&self, out: &mut String) {
        write_meta(out, self.name, self.help, "gauge");
        out.push_str(self.name);
        out.push(' ');
        out.push_str(&self.get().to_string());
        out.push('\n');
    }
}

/// A gauge over a closed label set.
pub struct GaugeVec<L: Label> {
    name: &'static str,
    help: &'static str,
    label_name: &'static str,
    values: Vec<AtomicI64>,
    marker: PhantomData<L>,
}

impl<L: Label> GaugeVec<L> {
    pub fn new(name: &'static str, help: &'static str, label_name: &'static str) -> Self {
        Self {
            name,
            help,
            label_name,
            values: L::ALL.iter().map(|_| AtomicI64::new(0)).collect(),
            marker: PhantomData,
        }
    }

    pub fn set(&self, label: L, value: i64) {
        if let Some(cell) = self.values.get(label.index()) {
            cell.store(value, Ordering::Relaxed);
        }
    }

    pub fn get(&self, label: L) -> i64 {
        self.values
            .get(label.index())
            .map(|cell| cell.load(Ordering::Relaxed))
            .unwrap_or(0)
    }

    pub fn render(&self, out: &mut String) {
        write_meta(out, self.name, self.help, "gauge");
        for label in L::ALL {
            out.push_str(self.name);
            out.push('{');
            out.push_str(self.label_name);
            out.push_str(r#"=""#);
            out.push_str(&escape(label.label()));
            out.push_str(r#""} "#);
            out.push_str(&self.get(*label).to_string());
            out.push('\n');
        }
    }
}

/// The natural bucket bound as it appears in an `le` label.
fn format_bound(bound: f64) -> String {
    if bound.fract() == 0.0 {
        format!("{}", bound as u64)
    } else {
        format!("{bound}")
    }
}

fn format_sum(sum: f64) -> String {
    if sum.fract() == 0.0 {
        format!("{}", sum as u64)
    } else {
        format!("{sum:.3}")
    }
}

/// One histogram's cells. Every finite bucket holds the cumulative count, so
/// each rendered `le` line only ever increases under any interleaving.
#[derive(Default)]
struct Bell {
    buckets: [AtomicU64; DURATION_BUCKETS_MS.len()],
    count: AtomicU64,
    /// The sum in microseconds, so the accumulator stays an integer.
    sum_micros: AtomicU64,
}

impl Bell {
    fn observe(&self, value_ms: f64) {
        let value_ms = if value_ms.is_finite() {
            value_ms.max(0.0)
        } else {
            0.0
        };
        let micros = (value_ms * 1000.0).round();
        let micros = if micros >= u64::MAX as f64 {
            u64::MAX
        } else {
            micros as u64
        };
        self.sum_micros.fetch_add(micros, Ordering::Relaxed);
        self.count.fetch_add(1, Ordering::Relaxed);
        for (index, bound) in DURATION_BUCKETS_MS.iter().enumerate() {
            if value_ms <= *bound
                && let Some(cell) = self.buckets.get(index)
            {
                cell.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    fn count(&self) -> u64 {
        self.count.load(Ordering::Relaxed)
    }

    fn sum_ms(&self) -> f64 {
        self.sum_micros.load(Ordering::Relaxed) as f64 / 1000.0
    }

    fn bucket(&self, index: usize) -> u64 {
        self.buckets
            .get(index)
            .map(|cell| cell.load(Ordering::Relaxed))
            .unwrap_or(0)
    }

    fn render(&self, out: &mut String, name: &str, label_prefix: &str) {
        for (index, bound) in DURATION_BUCKETS_MS.iter().enumerate() {
            out.push_str(name);
            out.push_str(r#"_bucket{"#);
            out.push_str(label_prefix);
            out.push_str(r#"le=""#);
            out.push_str(&format_bound(*bound));
            out.push_str(r#""} "#);
            out.push_str(&self.bucket(index).to_string());
            out.push('\n');
        }
        out.push_str(name);
        out.push_str(r#"_bucket{"#);
        out.push_str(label_prefix);
        out.push_str(r#"le="+Inf"} "#);
        out.push_str(&self.count().to_string());
        out.push('\n');
        let bare = label_prefix.trim_end_matches(',');
        out.push_str(name);
        out.push_str(r#"_sum{"#);
        out.push_str(bare);
        out.push_str(r#"} "#);
        out.push_str(&format_sum(self.sum_ms()));
        out.push('\n');
        out.push_str(name);
        out.push_str(r#"_count{"#);
        out.push_str(bare);
        out.push_str(r#"} "#);
        out.push_str(&self.count().to_string());
        out.push('\n');
    }
}

/// A duration histogram with the fixed buckets.
pub struct Histogram {
    name: &'static str,
    help: &'static str,
    bell: Bell,
}

impl Histogram {
    pub fn new(name: &'static str, help: &'static str) -> Self {
        Self {
            name,
            help,
            bell: Bell::default(),
        }
    }

    pub fn observe_ms(&self, value_ms: f64) {
        self.bell.observe(value_ms);
    }

    pub fn count(&self) -> u64 {
        self.bell.count()
    }

    pub fn sum_ms(&self) -> f64 {
        self.bell.sum_ms()
    }

    pub fn render(&self, out: &mut String) {
        write_meta(out, self.name, self.help, "histogram");
        self.bell.render(out, self.name, "");
    }
}

/// A duration histogram over a closed label set.
pub struct HistogramVec<L: Label> {
    name: &'static str,
    help: &'static str,
    label_name: &'static str,
    bells: Vec<Bell>,
    marker: PhantomData<L>,
}

impl<L: Label> HistogramVec<L> {
    pub fn new(name: &'static str, help: &'static str, label_name: &'static str) -> Self {
        Self {
            name,
            help,
            label_name,
            bells: L::ALL.iter().map(|_| Bell::default()).collect(),
            marker: PhantomData,
        }
    }

    pub fn observe_ms(&self, label: L, value_ms: f64) {
        if let Some(bell) = self.bells.get(label.index()) {
            bell.observe(value_ms);
        }
    }

    pub fn count(&self, label: L) -> u64 {
        self.bells
            .get(label.index())
            .map(Bell::count)
            .unwrap_or_default()
    }

    pub fn sum_ms(&self, label: L) -> f64 {
        self.bells
            .get(label.index())
            .map(Bell::sum_ms)
            .unwrap_or_default()
    }

    pub fn render(&self, out: &mut String) {
        write_meta(out, self.name, self.help, "histogram");
        for label in L::ALL {
            if let Some(bell) = self.bells.get(label.index()) {
                let mut prefix = String::with_capacity(self.label_name.len() + 24);
                prefix.push_str(self.label_name);
                prefix.push_str(r#"=""#);
                prefix.push_str(&escape(label.label()));
                prefix.push_str(r#"","#);
                bell.render(out, self.name, &prefix);
            }
        }
    }
}

/// The counted scope of `eggui_control_ops_total`: the eight closed,
/// instrumented ControlStore operation families, not every control method.
pub const CONTROL_OPS_SCOPE: &str = "eight_closed_families";

/// The process-wide metric families named by H006 section 5. The names and
/// label sets are frozen: later plans reference them and must not rename them.
pub struct Metrics {
    pub store_ops_total: CounterVec<StoreOp>,
    pub store_op_duration_ms: HistogramVec<StoreOp>,
    pub store_conn_opens_total: Counter,
    pub store_commit_duration_ms: Histogram,
    pub store_pool_inflight: Gauge,
    pub store_pool_wait_ms: Histogram,
    pub account_runtime_open: Gauge,
    pub account_runtime_opens_total: Counter,
    pub account_runtime_open_duration_ms: Histogram,
    pub scheduler_tick_duration_ms: HistogramVec<ScheduleLoop>,
    pub scheduler_accounts_visited_total: CounterVec<ScheduleLoop>,
    pub scheduler_due_total: CounterVec<ScheduleLoop>,
    pub runs_active: Gauge,
    pub sse_streams: Gauge,
    pub sse_replay_batches_total: Counter,
    pub provider_request_duration_ms: HistogramVec<ProviderOutcome>,
    pub events_appended_total: Counter,
    pub event_flush_ms: Histogram,
    pub control_ops_total: CounterVec<ControlOp>,
    pub store_busy_total: Counter,
}

impl Default for Metrics {
    fn default() -> Self {
        Self::new()
    }
}

impl Metrics {
    pub fn new() -> Self {
        Self {
            store_ops_total: CounterVec::new(
                "eggui_store_ops_total",
                "Store operations by operation kind.",
                "op",
            ),
            store_op_duration_ms: HistogramVec::new(
                "eggui_store_op_duration_ms",
                "Store operation duration in milliseconds by operation kind.",
                "op",
            ),
            store_conn_opens_total: Counter::new(
                "eggui_store_conn_opens_total",
                "SQLite connections opened.",
            ),
            store_commit_duration_ms: Histogram::new(
                "eggui_store_commit_duration_ms",
                "Store commit duration in milliseconds.",
            ),
            store_pool_inflight: Gauge::new(
                "eggui_store_pool_inflight",
                "Store operations currently holding a connection.",
            ),
            store_pool_wait_ms: Histogram::new(
                "eggui_store_pool_wait_ms",
                "Time spent waiting for a pooled connection, in milliseconds.",
            ),
            account_runtime_open: Gauge::new(
                "eggui_account_runtime_open",
                "Account runtimes currently open.",
            ),
            account_runtime_opens_total: Counter::new(
                "eggui_account_runtime_opens_total",
                "Account runtimes opened.",
            ),
            account_runtime_open_duration_ms: Histogram::new(
                "eggui_account_runtime_open_duration_ms",
                "Account runtime open duration in milliseconds.",
            ),
            scheduler_tick_duration_ms: HistogramVec::new(
                "eggui_scheduler_tick_duration_ms",
                "Worker tick duration in milliseconds by loop.",
                "loop",
            ),
            scheduler_accounts_visited_total: CounterVec::new(
                "eggui_scheduler_accounts_visited_total",
                "Accounts a worker loop resolved per tick, by loop.",
                "loop",
            ),
            scheduler_due_total: CounterVec::new(
                "eggui_scheduler_due_total",
                "Due work items a worker loop claimed, by loop.",
                "loop",
            ),
            runs_active: Gauge::new("eggui_runs_active", "Generation runs in flight."),
            sse_streams: Gauge::new("eggui_sse_streams", "Open SSE streams."),
            sse_replay_batches_total: Counter::new(
                "eggui_sse_replay_batches_total",
                "Run event replay batches emitted.",
            ),
            provider_request_duration_ms: HistogramVec::new(
                "eggui_provider_request_duration_ms",
                "Provider request duration in milliseconds by outcome.",
                "outcome",
            ),
            events_appended_total: Counter::new(
                "eggui_events_appended_total",
                "Persisted generation events.",
            ),
            event_flush_ms: Histogram::new(
                "eggui_event_flush_ms",
                "Generation event coalescing flush duration in milliseconds.",
            ),
            control_ops_total: CounterVec::new(
                "eggui_control_ops_total",
                "ControlStore calls in the eight closed instrumented families (account_read, session_lookup, session_touch, permissions_read, rate_charge, node_read, placement_read, work_queue); excludes other control methods.",
                "op",
            ),
            store_busy_total: Counter::new(
                "eggui_store_busy_total",
                "SQLite operations that returned busy or locked.",
            ),
        }
    }
}

/// One family as the exposition renderer knows it.
pub struct FamilyInfo {
    pub name: &'static str,
    pub kind: &'static str,
    pub label_sets: usize,
}

impl Metrics {
    /// Every family with its exposition kind and its number of distinct
    /// label sets. A family above the cardinality bound fails the metrics
    /// test, and a family missing from this list never renders.
    pub fn families(&self) -> Vec<FamilyInfo> {
        vec![
            FamilyInfo {
                name: "eggui_store_ops_total",
                kind: "counter",
                label_sets: StoreOp::ALL.len(),
            },
            FamilyInfo {
                name: "eggui_store_op_duration_ms",
                kind: "histogram",
                label_sets: StoreOp::ALL.len(),
            },
            FamilyInfo {
                name: "eggui_store_conn_opens_total",
                kind: "counter",
                label_sets: 1,
            },
            FamilyInfo {
                name: "eggui_store_commit_duration_ms",
                kind: "histogram",
                label_sets: 1,
            },
            FamilyInfo {
                name: "eggui_store_pool_inflight",
                kind: "gauge",
                label_sets: 1,
            },
            FamilyInfo {
                name: "eggui_store_pool_wait_ms",
                kind: "histogram",
                label_sets: 1,
            },
            FamilyInfo {
                name: "eggui_account_runtime_open",
                kind: "gauge",
                label_sets: 1,
            },
            FamilyInfo {
                name: "eggui_account_runtime_opens_total",
                kind: "counter",
                label_sets: 1,
            },
            FamilyInfo {
                name: "eggui_account_runtime_open_duration_ms",
                kind: "histogram",
                label_sets: 1,
            },
            FamilyInfo {
                name: "eggui_scheduler_tick_duration_ms",
                kind: "histogram",
                label_sets: ScheduleLoop::ALL.len(),
            },
            FamilyInfo {
                name: "eggui_scheduler_accounts_visited_total",
                kind: "counter",
                label_sets: ScheduleLoop::ALL.len(),
            },
            FamilyInfo {
                name: "eggui_scheduler_due_total",
                kind: "counter",
                label_sets: ScheduleLoop::ALL.len(),
            },
            FamilyInfo {
                name: "eggui_runs_active",
                kind: "gauge",
                label_sets: 1,
            },
            FamilyInfo {
                name: "eggui_sse_streams",
                kind: "gauge",
                label_sets: 1,
            },
            FamilyInfo {
                name: "eggui_sse_replay_batches_total",
                kind: "counter",
                label_sets: 1,
            },
            FamilyInfo {
                name: "eggui_provider_request_duration_ms",
                kind: "histogram",
                label_sets: ProviderOutcome::ALL.len(),
            },
            FamilyInfo {
                name: "eggui_events_appended_total",
                kind: "counter",
                label_sets: 1,
            },
            FamilyInfo {
                name: "eggui_event_flush_ms",
                kind: "histogram",
                label_sets: 1,
            },
            FamilyInfo {
                name: "eggui_control_ops_total",
                kind: "counter",
                label_sets: ControlOp::ALL.len(),
            },
            FamilyInfo {
                name: "eggui_store_busy_total",
                kind: "counter",
                label_sets: 1,
            },
        ]
    }

    /// Render every family as Prometheus text exposition format 0.0.4.
    /// Reads atomics only: it never opens a database and never awaits.
    pub fn render(&self) -> String {
        let mut out = String::with_capacity(8192);
        self.store_ops_total.render(&mut out);
        self.store_op_duration_ms.render(&mut out);
        self.store_conn_opens_total.render(&mut out);
        self.store_commit_duration_ms.render(&mut out);
        self.store_pool_inflight.render(&mut out);
        self.store_pool_wait_ms.render(&mut out);
        self.account_runtime_open.render(&mut out);
        self.account_runtime_opens_total.render(&mut out);
        self.account_runtime_open_duration_ms.render(&mut out);
        self.scheduler_tick_duration_ms.render(&mut out);
        self.scheduler_accounts_visited_total.render(&mut out);
        self.scheduler_due_total.render(&mut out);
        self.runs_active.render(&mut out);
        self.sse_streams.render(&mut out);
        self.sse_replay_batches_total.render(&mut out);
        self.provider_request_duration_ms.render(&mut out);
        self.events_appended_total.render(&mut out);
        self.event_flush_ms.render(&mut out);
        self.control_ops_total.render(&mut out);
        self.store_busy_total.render(&mut out);
        out
    }
}

static GLOBAL: OnceLock<Metrics> = OnceLock::new();

/// The process-wide registry. Production wiring records into this one, so the
/// admin route and every account store share a single window. A test that needs
/// an isolated counter builds its own Metrics instead.
pub fn global() -> &'static Metrics {
    GLOBAL.get_or_init(Metrics::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_label_index_matches_its_position_in_all() {
        for (position, label) in StoreOp::ALL.iter().enumerate() {
            assert_eq!(label.index(), position, "{label:?}");
        }
        for (position, label) in ScheduleLoop::ALL.iter().enumerate() {
            assert_eq!(label.index(), position, "{label:?}");
        }
        for (position, label) in ProviderOutcome::ALL.iter().enumerate() {
            assert_eq!(label.index(), position, "{label:?}");
        }
        for (position, label) in ControlOp::ALL.iter().enumerate() {
            assert_eq!(label.index(), position, "{label:?}");
        }
        for label in StoreOp::ALL {
            assert_eq!(
                StoreOp::ALL
                    .iter()
                    .filter(|other| other.label() == label.label())
                    .count(),
                1,
                "duplicate label {}",
                label.label()
            );
        }
        for label in ControlOp::ALL {
            assert_eq!(
                ControlOp::ALL
                    .iter()
                    .filter(|other| other.label() == label.label())
                    .count(),
                1,
                "duplicate label {}",
                label.label()
            );
        }
    }

    #[test]
    fn a_labeled_increment_touches_only_its_own_series() {
        let metrics = Metrics::new();
        metrics.store_ops_total.inc(StoreOp::EventAppend);
        metrics.store_ops_total.add(StoreOp::EventAppend, 4);
        assert_eq!(metrics.store_ops_total.get(StoreOp::EventAppend), 5);
        for label in StoreOp::ALL
            .iter()
            .filter(|label| **label != StoreOp::EventAppend)
        {
            assert_eq!(metrics.store_ops_total.get(*label), 0, "{label:?}");
        }
    }

    #[test]
    fn histogram_buckets_are_cumulative_and_include_inf() {
        let metrics = Metrics::new();
        let histogram = &metrics.store_op_duration_ms;
        histogram.observe_ms(StoreOp::RunRead, 0.5);
        histogram.observe_ms(StoreOp::RunRead, 3.0);
        histogram.observe_ms(StoreOp::RunRead, 50_000.0);
        assert_eq!(histogram.count(StoreOp::RunRead), 3);
        let text = metrics.render();
        assert!(text.contains("eggui_store_op_duration_ms_bucket{op=\"run_read\",le=\"1\"} 1"));
        assert!(text.contains("eggui_store_op_duration_ms_bucket{op=\"run_read\",le=\"5\"} 2"));
        assert!(text.contains("eggui_store_op_duration_ms_bucket{op=\"run_read\",le=\"10000\"} 2"));
        assert!(text.contains("eggui_store_op_duration_ms_bucket{op=\"run_read\",le=\"+Inf\"} 3"));
        assert!(text.contains("eggui_store_op_duration_ms_count{op=\"run_read\"} 3"));
        assert!(text.contains("eggui_store_op_duration_ms_count{op=\"other\"} 0"));
    }

    #[test]
    fn histogram_survives_non_finite_and_negative_values() {
        let metrics = Metrics::new();
        metrics.store_commit_duration_ms.observe_ms(f64::NAN);
        metrics.store_commit_duration_ms.observe_ms(f64::INFINITY);
        metrics.store_commit_duration_ms.observe_ms(-4.0);
        assert_eq!(metrics.store_commit_duration_ms.count(), 3);
        assert!(metrics.store_commit_duration_ms.sum_ms().is_finite());
    }

    #[test]
    fn gauge_moves_both_ways_and_renders() {
        let metrics = Metrics::new();
        metrics.runs_active.inc();
        metrics.runs_active.inc();
        metrics.runs_active.dec();
        assert_eq!(metrics.runs_active.get(), 1);
        assert!(metrics.render().contains("eggui_runs_active 1"));
        metrics.runs_active.set(-2);
        assert!(metrics.render().contains("eggui_runs_active -2"));
    }

    #[test]
    fn every_family_renders_with_its_help_and_type() {
        let metrics = Metrics::new();
        let text = metrics.render();
        assert_eq!(metrics.families().len(), 20);
        assert!(text.contains(
            "# HELP eggui_control_ops_total ControlStore calls in the eight closed instrumented families"
        ));
        assert!(text.contains("excludes other control methods"));
        for family in metrics.families() {
            assert!(
                text.contains(&format!("# HELP {} ", family.name)),
                "missing HELP for {}",
                family.name
            );
            assert!(
                text.contains(&format!("# TYPE {} {}", family.name, family.kind)),
                "missing or wrong TYPE for {}",
                family.name
            );
        }
    }

    #[test]
    fn labels_stay_inside_the_closed_set_and_never_grow_the_scrape() {
        let metrics = Metrics::new();
        assert_eq!(metrics.families().len(), 20);
        for family in metrics.families() {
            assert!(
                family.label_sets <= 64,
                "{} declares {} label sets",
                family.name,
                family.label_sets
            );
        }
        let before = metrics.render().lines().count();
        for _ in 0..2_000 {
            metrics.store_ops_total.inc(StoreOp::Other);
            metrics.control_ops_total.inc(ControlOp::WorkQueue);
            metrics.events_appended_total.inc();
        }
        let text = metrics.render();
        assert_eq!(text.lines().count(), before);
        assert_eq!(metrics.control_ops_total.get(ControlOp::WorkQueue), 2_000);
        assert_eq!(metrics.events_appended_total.value(), 2_000);
        for untrusted in [
            "account-id-sentinel",
            "session-secret-sentinel",
            "prompt-content-sentinel",
        ] {
            assert!(
                !text.contains(untrusted),
                "unexpected scrape content: {untrusted}"
            );
        }
    }

    #[test]
    fn exposition_lines_are_parseable() {
        let metrics = Metrics::new();
        metrics.store_ops_total.add(StoreOp::EventAppend, 7);
        metrics.sse_replay_batches_total.add(3);
        metrics.control_ops_total.inc(ControlOp::SessionLookup);
        metrics.events_appended_total.inc();
        let text = metrics.render();
        for line in text.lines() {
            if line.starts_with('#') || line.is_empty() {
                continue;
            }
            let (series, value) = line
                .rsplit_once(' ')
                .unwrap_or_else(|| panic!("no space in {line}"));
            assert!(!series.is_empty(), "{line}");
            assert!(
                value.parse::<f64>().is_ok_and(|parsed| parsed.is_finite()),
                "unparseable value in {line}"
            );
        }
        assert!(text.contains("eggui_store_ops_total{op=\"event_append\"} 7"));
        assert!(text.contains("eggui_sse_replay_batches_total 3"));
        assert!(text.contains(r#"eggui_control_ops_total{op="session_lookup"} 1"#));
        assert!(text.contains("eggui_events_appended_total 1"));
    }

    #[test]
    fn a_plain_label_value_needs_no_escaping() {
        assert_eq!(escape("event_append"), "event_append");
    }
}
