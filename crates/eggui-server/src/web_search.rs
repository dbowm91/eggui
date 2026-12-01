//! Adaptive regular-web-search budgets, deterministic relevance filtering, query
//! portfolio construction, and structured target resolvers (ADR-0009, M009).
//!
//! This module is deliberately free of run/store state so the budget, filter,
//! extraction, and parsing logic can be unit tested without a provider or a
//! database. Deep research does not use these helpers.

use std::{
    collections::{HashMap, HashSet},
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    time::{Duration, Instant},
};

use eggui_integrations::eggsearch::{
    EggsearchCapabilities, EggsearchClient, EggsearchInfo, Evidence, SearchOptions,
};
use sha2::{Digest, Sha256};
use url::Url;

/// Eggsearch caps a single search at ten cards and three excerpts.
pub const MAX_RESULTS_CAP: usize = 10;
pub const MAX_EXCERPTS_CAP: usize = 3;
/// Bounded per-resolver network allowance (the caller also applies a total cap).
pub const RESOLVER_TIMEOUT: Duration = Duration::from_secs(6);
pub const MAX_RESOLVER_TARGETS: usize = 4;

/// Curated host allowlist for URLs derived from a registry body. A registry
/// response can name any public host; only these hosts (and owner extensions)
/// become high-authority resolver evidence.
pub const DEFAULT_RESOLVER_HOSTS: &[&str] = &[
    "github.com",
    "gitlab.com",
    "codeberg.org",
    "gitea.com",
    "forgejo.org",
    "crates.io",
    "docs.rs",
    "pypi.org",
    "npmjs.com",
    "wikipedia.org",
    "arxiv.org",
    "doi.org",
    "crossref.org",
];
pub const MAX_RESOLVER_EXTRA_HOSTS: usize = 32;
pub const MAX_RESOLVER_HOST_CHARS: usize = 253;
pub const MAX_DEGRADED_EVIDENCE: usize = 3;
pub const READINESS_CACHE_TTL_MS: i64 = 10 * 60 * 1000;

/// Process-local capability state survives a failed probe only while the last
/// successful result is recent enough to avoid advertising a stale contract.
#[derive(Debug, Clone, Default)]
pub struct EggsearchReadiness {
    pub tools: Vec<String>,
    /// The capability set resolved from the advertised names (ADR-0037). It is
    /// rebuilt on every successful probe and kept through a failed one.
    pub capabilities: EggsearchCapabilities,
    pub server_name: Option<String>,
    pub server_version: Option<String>,
    pub protocol: Option<String>,
    pub checked_at_ms: Option<i64>,
    pub last_ok_at_ms: Option<i64>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SearchRunStatus {
    pub readiness: String,
    pub cache_age_ms: Option<i64>,
    pub degraded_fallback_enabled: bool,
    pub allow_unlisted_fetch: bool,
    pub unlisted_fetches: u32,
}

impl Default for SearchRunStatus {
    fn default() -> Self {
        Self {
            readiness: "unavailable".into(),
            cache_age_ms: None,
            degraded_fallback_enabled: true,
            allow_unlisted_fetch: true,
            unlisted_fetches: 0,
        }
    }
}

impl EggsearchReadiness {
    pub fn record_success(&mut self, info: EggsearchInfo, now_ms: i64) {
        self.tools = info.tools;
        self.capabilities = info.capabilities;
        self.server_name = Some(info.server_name);
        self.server_version = Some(info.server_version);
        self.protocol = Some(info.protocol);
        self.checked_at_ms = Some(now_ms);
        self.last_ok_at_ms = Some(now_ms);
        self.last_error = None;
    }

    pub fn record_failure(&mut self, error: &str, now_ms: i64) {
        self.checked_at_ms = Some(now_ms);
        self.last_error = Some(error.chars().take(240).collect());
    }

    pub fn state(&self, now_ms: i64) -> &'static str {
        match self.last_ok_at_ms {
            Some(last_ok) if now_ms.saturating_sub(last_ok) <= READINESS_CACHE_TTL_MS => {
                if self.checked_at_ms == Some(last_ok) {
                    "ready"
                } else {
                    "cached"
                }
            }
            Some(_) if self.last_error.is_some() => "degraded",
            _ => "unavailable",
        }
    }

    pub fn is_ready(&self, now_ms: i64) -> bool {
        matches!(self.state(now_ms), "ready" | "cached")
    }

    pub fn cache_age_ms(&self, now_ms: i64) -> Option<i64> {
        self.last_ok_at_ms
            .map(|last_ok| now_ms.saturating_sub(last_ok).max(0))
    }
}

const BLOCKLIST_DOMAINS: &[&str] = &[
    "pinterest.com",
    "facebook.com",
    "quora.com",
    "slideshare.net",
    "coursehero.com",
    "chegg.com",
];

const MAX_CARDS_PER_DOMAIN: usize = 3;
const MAX_OFFICIAL_CARDS_PER_DOMAIN: usize = 4;
const MAX_LOOKALIKE_FALLBACKS: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchTier {
    Standard,
    Thorough,
}

impl SearchTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Thorough => "thorough",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "standard" => Some(Self::Standard),
            "thorough" => Some(Self::Thorough),
            _ => None,
        }
    }
}

/// A run-local retrieval budget. Arithmetic invariant:
/// `provider_requests >= tool_calls + reserved_finalization`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResearchBudget {
    pub tier: SearchTier,
    pub deadline: Duration,
    pub provider_requests: u32,
    pub tool_calls: u32,
    pub searches: u32,
    pub fetches: u32,
    pub reserved_finalization: u32,
    pub subagent_share: u32,
    pub max_results: usize,
    pub excerpt_count: usize,
}

impl ResearchBudget {
    pub fn standard(deadline: Duration) -> Self {
        Self {
            tier: SearchTier::Standard,
            deadline,
            provider_requests: 16,
            tool_calls: 14,
            searches: 6,
            fetches: 8,
            reserved_finalization: 2,
            subagent_share: 4,
            max_results: 8,
            excerpt_count: 2,
        }
    }

    pub fn thorough(deadline: Duration) -> Self {
        Self {
            tier: SearchTier::Thorough,
            deadline,
            provider_requests: 60,
            tool_calls: 50,
            searches: 20,
            fetches: 30,
            reserved_finalization: 2,
            subagent_share: 12,
            max_results: 10,
            excerpt_count: 3,
        }
    }

    /// Exhaustive explicit deep-research profile (ADR-0013 / Integration M008).
    /// The deadline is the run's wall clock; the model-facing caps are ceilings,
    /// not targets. Arithmetic invariant holds: 60 >= 50 + 2.
    pub fn deep_exhaustive(deadline: Duration) -> Self {
        Self {
            tier: SearchTier::Thorough,
            deadline,
            provider_requests: 60,
            tool_calls: 50,
            searches: 40,
            fetches: 60,
            reserved_finalization: 2,
            subagent_share: 0,
            max_results: 12,
            excerpt_count: 3,
        }
    }

    /// One-step escalation. Never called twice for a run.
    pub fn escalated(self) -> Self {
        Self::thorough(self.deadline)
    }

    pub fn allows_tools(self, provider_requests: u32, tool_calls: u32) -> bool {
        provider_requests.saturating_add(self.reserved_finalization) < self.provider_requests
            && tool_calls < self.tool_calls
    }
}

/// Monotonic wall-clock budget for regular runs. Deep research uses
/// `DeepResearchClock`, which adds stage reserves on top of this idea.
#[derive(Debug, Clone)]
pub struct BudgetClock {
    start: Instant,
    deadline: Duration,
}

impl BudgetClock {
    pub fn new(deadline: Duration) -> Self {
        Self {
            start: Instant::now(),
            deadline,
        }
    }

    pub fn elapsed(&self) -> Duration {
        self.start.elapsed()
    }

    pub fn remaining(&self) -> Duration {
        self.deadline.saturating_sub(self.elapsed())
    }

    pub fn expired(&self) -> bool {
        self.elapsed() >= self.deadline
    }

    /// True from roughly 80% of the deadline: stop opening new work and synthesize.
    pub fn synthesis_due(&self) -> bool {
        self.elapsed().as_millis() * 5 >= self.deadline.as_millis() * 4
    }

    /// Raises the deadline to at least `deadline` measured from the same start.
    pub fn extend(&mut self, deadline: Duration) {
        if deadline > self.deadline {
            self.deadline = deadline;
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FilterTrace {
    pub total: usize,
    pub kept: usize,
    pub dropped: usize,
    pub reasons: Vec<(String, usize)>,
    pub queries: Vec<String>,
}

impl FilterTrace {
    pub fn reason_summary(&self) -> String {
        self.reasons
            .iter()
            .filter(|(_, count)| *count > 0)
            .map(|(reason, count)| format!("{reason} {count}"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[derive(Debug, Clone)]
pub struct FilterOutcome {
    pub kept: Vec<Evidence>,
    pub degraded: Vec<Evidence>,
    pub trace: FilterTrace,
    pub exact_target: bool,
}

fn bump_reason(reasons: &mut Vec<(String, usize)>, reason: &str) {
    if let Some(entry) = reasons.iter_mut().find(|(name, _)| name == reason) {
        entry.1 += 1;
    } else {
        reasons.push((reason.to_owned(), 1));
    }
}

/// Normalizes text for deterministic target matching. Hyphens and underscores
/// are preserved so `cargo-cleanme` remains a single searchable token.
fn normalize_text(value: &str) -> String {
    value
        .to_lowercase()
        .chars()
        .filter(|ch| ch.is_alphanumeric() || *ch == '-' || *ch == '_')
        .collect()
}

fn canonical_url(value: &str) -> Option<String> {
    let mut url = Url::parse(value).ok()?;
    url.set_fragment(None);
    if url.path().is_empty() {
        url.set_path("/");
    } else if url.path().len() > 1 && url.path().ends_with('/') {
        let trimmed = url.path().trim_end_matches('/').to_owned();
        url.set_path(&trimmed);
    }
    Some(url.to_string())
}

fn canonical_key(value: &str) -> String {
    canonical_url(value).unwrap_or_else(|| value.trim().to_ascii_lowercase())
}

fn evidence_domain(ev: &Evidence) -> String {
    if !ev.metadata.domain.is_empty() {
        return ev
            .metadata
            .domain
            .trim()
            .trim_start_matches("www.")
            .to_ascii_lowercase();
    }
    Url::parse(&ev.url)
        .ok()
        .and_then(|url| url.host_str().map(|host| host.to_owned()))
        .unwrap_or_default()
        .trim_start_matches("www.")
        .to_ascii_lowercase()
}

fn is_blocklisted(domain: &str) -> bool {
    !domain.is_empty()
        && BLOCKLIST_DOMAINS
            .iter()
            .any(|blocked| domain == *blocked || domain.ends_with(&format!(".{blocked}")))
}

fn authority_rank(authority: &str) -> u8 {
    match authority.trim().to_ascii_lowercase().as_str() {
        "high" | "official" => 3,
        "medium" => 2,
        "low" => 1,
        _ => 0,
    }
}

fn is_authoritative(ev: &Evidence) -> bool {
    authority_rank(&ev.metadata.authority) >= 3
}

fn is_weak(ev: &Evidence) -> bool {
    ev.metadata.relevance.trim().eq_ignore_ascii_case("weak")
        && ev.metadata.confidence.trim().eq_ignore_ascii_case("low")
        && authority_rank(&ev.metadata.authority) < 3
}

fn evidence_matches_target(ev: &Evidence, normalized_target: &str) -> bool {
    if normalized_target.is_empty() {
        return false;
    }
    let haystack = normalize_text(&format!(
        "{} {} {} {}",
        ev.title, ev.url, ev.snippet, ev.metadata.domain
    ));
    haystack.contains(normalized_target)
}

/// Drops noise before results enter the main context. Blocklisted and duplicate
/// cards never reappear anywhere. Weak cards never enter `kept`; up to three are
/// retained in `degraded` so the caller can offer them only as an explicitly
/// labelled and qualified fallback. The all-dropped fallback is chosen only from
/// cards that passed the blocklist and weakness checks and were dropped for
/// lookalike/limit/diversity reasons. When nothing survives, `kept` is empty so
/// the caller can emit `no_relevant_evidence`. Trace reasons: `weak`,
/// `lookalike`, `duplicate`, `domain_diversity`, `blocklist`, `limit`,
/// `all_dropped_fallback`.
pub fn filter_evidence(items: Vec<Evidence>, target: Option<&str>, limit: usize) -> FilterOutcome {
    let total = items.len();
    let mut trace = FilterTrace {
        total,
        ..Default::default()
    };
    let limit = limit.max(1);
    let normalized_target = target.map(normalize_text).unwrap_or_default();

    let mut seen = HashSet::new();
    let mut eligible: Vec<Evidence> = Vec::new();
    let mut degraded = Vec::new();
    for ev in items {
        if !seen.insert(canonical_key(&ev.url)) {
            bump_reason(&mut trace.reasons, "duplicate");
            continue;
        }
        if is_blocklisted(&evidence_domain(&ev)) {
            bump_reason(&mut trace.reasons, "blocklist");
            continue;
        }
        if is_weak(&ev) {
            bump_reason(&mut trace.reasons, "weak");
            if degraded.len() < MAX_DEGRADED_EVIDENCE {
                degraded.push(ev);
            }
            continue;
        }
        eligible.push(ev);
    }
    // Only cards that survived blocklist/weak checks may become the labelled
    // all-dropped fallback.
    let fallback_pool = eligible.clone();

    let mut exact: Vec<Evidence> = Vec::new();
    let mut others: Vec<Evidence> = Vec::new();
    for ev in eligible {
        if evidence_matches_target(&ev, &normalized_target) {
            exact.push(ev);
        } else {
            others.push(ev);
        }
    }

    let exact_target = !exact.is_empty();
    let mut kept: Vec<Evidence> = Vec::new();
    if exact_target {
        kept.extend(exact);
        // Non-exact cards for a resolved target stay out of the main context,
        // except for a small labelled fallback when the exact set is thin.
        let fallback_room = limit
            .saturating_sub(kept.len())
            .min(MAX_LOOKALIKE_FALLBACKS);
        let mut fallbacks = 0;
        for mut ev in others {
            if fallbacks < fallback_room {
                if !ev
                    .metadata
                    .quality_reasons
                    .iter()
                    .any(|reason| reason == "lookalike")
                {
                    ev.metadata.quality_reasons.push("lookalike".into());
                }
                kept.push(ev);
                fallbacks += 1;
                bump_reason(&mut trace.reasons, "lookalike_kept");
            } else {
                bump_reason(&mut trace.reasons, "lookalike");
            }
        }
    } else {
        kept = others;
    }

    let mut per_domain: HashMap<String, usize> = HashMap::new();
    let mut diverse: Vec<Evidence> = Vec::new();
    for ev in kept {
        let domain = evidence_domain(&ev);
        let cap = if is_authoritative(&ev) {
            MAX_OFFICIAL_CARDS_PER_DOMAIN
        } else {
            MAX_CARDS_PER_DOMAIN
        };
        let count = per_domain.entry(domain).or_insert(0);
        if *count >= cap {
            bump_reason(&mut trace.reasons, "domain_diversity");
            continue;
        }
        *count += 1;
        diverse.push(ev);
    }

    if diverse.len() > limit {
        for _ in diverse.drain(limit..) {
            bump_reason(&mut trace.reasons, "limit");
        }
    }

    if diverse.is_empty()
        && let Some(mut best) = fallback_pool.into_iter().max_by(|a, b| {
            authority_rank(&a.metadata.authority)
                .cmp(&authority_rank(&b.metadata.authority))
                .then_with(|| {
                    a.metadata
                        .confidence
                        .cmp(&b.metadata.confidence)
                        .then_with(|| a.metadata.relevance.cmp(&b.metadata.relevance))
                })
        })
    {
        best.metadata
            .quality_reasons
            .push("all_dropped_fallback".into());
        bump_reason(&mut trace.reasons, "all_dropped_fallback");
        diverse.push(best);
    }

    trace.kept = diverse.len();
    trace.dropped = total.saturating_sub(trace.kept);
    FilterOutcome {
        kept: diverse,
        degraded,
        trace,
        exact_target,
    }
}

/// Rejects obvious non-public destinations before Eggsearch sees an unlisted URL.
/// Eggsearch still owns DNS resolution and redirect checks for every hop.
pub fn unlisted_fetch_url_allowed(value: &str) -> bool {
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    if !matches!(url.scheme(), "http" | "https") || url.username() != "" || url.password().is_some()
    {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    if let Ok(address) = host.parse::<IpAddr>() {
        return match address {
            IpAddr::V4(address) => public_ipv4(address),
            IpAddr::V6(address) => public_ipv6(address),
        };
    }
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    !host.is_empty()
        && host.contains('.')
        && ![
            "localhost",
            "local",
            "internal",
            "lan",
            "home",
            "test",
            "invalid",
            "example",
        ]
        .iter()
        .any(|suffix| host == *suffix || host.ends_with(&format!(".{suffix}")))
}

fn public_ipv4(address: Ipv4Addr) -> bool {
    let [a, b, c, _] = address.octets();
    !(a == 0
        || a == 10
        || a == 127
        || a >= 224
        || (a == 100 && (64..=127).contains(&b))
        || (a == 169 && b == 254)
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && (b == 0 || b == 168))
        || (a == 192 && b == 88 && c == 99)
        || (a == 198 && (b == 18 || b == 19 || b == 51 && c == 100))
        || (a == 203 && b == 0 && c == 113))
}

fn public_ipv6(address: Ipv6Addr) -> bool {
    let segments = address.segments();
    if segments[..5] == [0, 0, 0, 0, 0] && segments[5] == 0xffff {
        let mapped = Ipv4Addr::new(
            (segments[6] >> 8) as u8,
            segments[6] as u8,
            (segments[7] >> 8) as u8,
            segments[7] as u8,
        );
        return public_ipv4(mapped);
    }
    let first = segments[0];
    (first & 0xe000) == 0x2000
        && !(first == 0x2001 && segments[1] == 0x0db8)
        && !(first == 0x2001 && segments[1] == 0x0002)
}

fn has_code_or_docs_signal(lower: &str) -> bool {
    const SIGNALS: &[&str] = &[
        "code",
        "docs",
        "documentation",
        "api",
        "crate",
        "package",
        "repository",
        "repo",
        "github",
        "gitlab",
        "library",
        "sdk",
        "install",
        "npm",
        "pypi",
        "cargo",
        "cli",
        "rust",
        "python",
        "javascript",
    ];
    lower
        .split(|ch: char| !ch.is_alphanumeric())
        .any(|word| SIGNALS.contains(&word))
}

/// Builds the bounded query portfolio. Always includes the original query and
/// at most two deterministic variants (docs intent, exact quote, domain filter).
/// A domain-filtered variant keeps its own `include_domains`; callers must not
/// overwrite it with the base options' (empty) domain list.
pub fn query_portfolio(query: &str, target: Option<&str>) -> Vec<SearchOptions> {
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }
    let mut out = vec![SearchOptions {
        query: query.to_owned(),
        ..SearchOptions::default()
    }];
    let lower = query.to_lowercase();
    if has_code_or_docs_signal(&lower) && out.len() < 3 {
        out.push(SearchOptions {
            query: query.to_owned(),
            intent: Some("docs".into()),
            ..SearchOptions::default()
        });
    }
    if target.is_some() && out.len() < 3 {
        out.push(SearchOptions {
            query: query.to_owned(),
            include_domains: vec!["crates.io".into(), "docs.rs".into(), "github.com".into()],
            ..SearchOptions::default()
        });
    }
    if query.split_whitespace().count() >= 3 && out.len() < 3 {
        out.push(SearchOptions {
            query: format!("\"{query}\""),
            ..SearchOptions::default()
        });
    }
    out.truncate(3);
    out
}

/// Maps a model-supplied `context_size` to explicit result/excerpt caps bounded
/// by the current tier. Sending the mapping as caps (instead of forwarding
/// `context_size` alongside caps) keeps the server and Eggsearch in agreement.
pub fn context_size_caps(context_size: &str, budget: &ResearchBudget) -> Option<(usize, usize)> {
    match context_size.trim().to_ascii_lowercase().as_str() {
        "low" => Some((4, 1)),
        "medium" => Some((8, 2)),
        "high" => Some((
            budget.max_results.min(MAX_RESULTS_CAP),
            budget.excerpt_count.min(MAX_EXCERPTS_CAP),
        )),
        _ => None,
    }
}

/// Extracts a quoted or backticked token to use as a deterministic filter target.
pub fn quoted_target(query: &str) -> Option<String> {
    for delimiter in ['`', '"'] {
        if let Some(start) = query.find(delimiter)
            && let Some(relative_end) = query[start + delimiter.len_utf8()..].find(delimiter)
        {
            let inner = query
                [start + delimiter.len_utf8()..start + delimiter.len_utf8() + relative_end]
                .trim();
            if !inner.is_empty()
                && inner.chars().count() <= 128
                && !inner.chars().any(char::is_whitespace)
            {
                return Some(inner.to_owned());
            }
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum ResolverKind {
    /// Try crates.io, then PyPI, then npm for one token.
    Package,
    Crate,
    PyPI,
    Npm,
    GitHub,
    GitLab,
    Codeberg,
    Gitea,
    Forgejo,
    Wikipedia,
    Arxiv,
    Doi,
}

impl ResolverKind {
    fn is_code_host(self) -> bool {
        matches!(
            self,
            Self::GitHub | Self::GitLab | Self::Codeberg | Self::Gitea | Self::Forgejo
        )
    }

    fn is_package(self) -> bool {
        matches!(self, Self::Package | Self::Crate | Self::PyPI | Self::Npm)
    }

    fn host(self) -> Option<&'static str> {
        match self {
            Self::GitHub => Some("github.com"),
            Self::GitLab => Some("gitlab.com"),
            Self::Codeberg => Some("codeberg.org"),
            Self::Gitea | Self::Forgejo => None,
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolverTarget {
    pub kind: ResolverKind,
    pub display: String,
    pub owner: Option<String>,
    pub repo: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ResolverOutcome {
    pub evidence: Vec<Evidence>,
    pub warnings: Vec<String>,
    /// True only when a code-host or package target actually produced evidence.
    /// Unresolved targets (no registry hit, rejected host, timeout) keep this
    /// false so a failed guess never escalates the run to Thorough.
    pub multi_artifact: bool,
}

/// Chooses the deterministic filter hint after resolution. A single resolved
/// target narrows filtering only when it produced evidence; multi-target prompts
/// stay unnarrowed, and a failed resolver leaves the hint unset.
pub fn resolved_target_hint(
    targets: &[ResolverTarget],
    outcome: &ResolverOutcome,
) -> Option<String> {
    (targets.len() == 1 && !outcome.evidence.is_empty()).then(|| targets[0].display.clone())
}

/// Validates an owner-supplied resolver hostname: hostname labels only, no
/// scheme, path, port, or userinfo. Length is bounded to 253 characters.
pub fn valid_resolver_host(value: &str) -> bool {
    let value = value.trim().trim_end_matches('.');
    if value.is_empty() || value.len() > MAX_RESOLVER_HOST_CHARS || !value.contains('.') {
        return false;
    }
    value
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-'))
        && value.split('.').all(|label| {
            !label.is_empty()
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.len() <= 63
        })
}

/// True when a registry-derived URL points at a curated host or an owner
/// extension. Subdomains of an allowed host are accepted (`en.wikipedia.org`).
pub fn resolver_host_allowed(url: &str, extra_hosts: &[String]) -> bool {
    let Some(host) = Url::parse(url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
    else {
        return false;
    };
    let host = host.trim_start_matches("www.").to_ascii_lowercase();
    let matches = |allowed: &str| {
        let allowed = allowed
            .trim()
            .trim_end_matches('.')
            .trim_start_matches("www.")
            .to_ascii_lowercase();
        !allowed.is_empty() && (host == allowed || host.ends_with(&format!(".{allowed}")))
    };
    DEFAULT_RESOLVER_HOSTS
        .iter()
        .any(|allowed| matches(allowed))
        || extra_hosts.iter().any(|allowed| matches(allowed))
}

/// M010: exposes a validated repository locator for a code-host resolver
/// target. Additive helper; it does not change M009 resolution semantics.
pub fn code_host_locator(
    target: &ResolverTarget,
) -> Option<eggui_integrations::eggsearch::RepoLocator> {
    if !target.kind.is_code_host() {
        return None;
    }
    let host = target.kind.host()?;
    let host = host
        .strip_suffix(".com")
        .or_else(|| host.strip_suffix(".org"))
        .unwrap_or(host);
    eggui_integrations::eggsearch::RepoLocator::new(
        host,
        target.owner.as_deref()?,
        target.repo.as_deref()?,
    )
    .ok()
}

/// `[A-Za-z0-9][A-Za-z0-9._-]{0,127}` with no path separators.
fn valid_name(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    if value.chars().count() > 128 {
        return false;
    }
    if !value
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
    {
        return false;
    }
    if value.contains("..") {
        return false;
    }
    value
        .chars()
        .next_back()
        .is_some_and(|ch| ch.is_ascii_alphanumeric())
}

fn trimmed_token(raw: &str) -> &str {
    raw.trim_matches(|ch: char| {
        !ch.is_ascii_alphanumeric() && !matches!(ch, '/' | ':' | '.' | '_' | '-')
    })
}

fn push_target(out: &mut Vec<ResolverTarget>, target: ResolverTarget) {
    let duplicate = out.iter().any(|existing| {
        existing.kind == target.kind
            && existing.display.eq_ignore_ascii_case(&target.display)
            && existing.owner == target.owner
            && existing.repo == target.repo
    });
    if !duplicate && out.len() < MAX_RESOLVER_TARGETS {
        out.push(target);
    }
}

fn code_host_target(kind: ResolverKind, segments: &[&str]) -> Option<ResolverTarget> {
    if segments.len() < 2 {
        return None;
    }
    let owner = segments[0];
    let repo = segments[1].strip_suffix(".git").unwrap_or(segments[1]);
    if !valid_name(owner) || !valid_name(repo) {
        return None;
    }
    Some(ResolverTarget {
        kind,
        display: format!("{owner}/{repo}"),
        owner: Some(owner.to_owned()),
        repo: Some(repo.to_owned()),
    })
}

fn target_from_url(raw: &str) -> Option<ResolverTarget> {
    let url = Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let host = url
        .host_str()?
        .trim_start_matches("www.")
        .to_ascii_lowercase();
    let segments: Vec<&str> = url
        .path_segments()
        .map(|segments| segments.filter(|segment| !segment.is_empty()).collect())
        .unwrap_or_default();
    match host.as_str() {
        "github.com" => code_host_target(ResolverKind::GitHub, &segments),
        "gitlab.com" => code_host_target(ResolverKind::GitLab, &segments),
        "codeberg.org" => code_host_target(ResolverKind::Codeberg, &segments),
        "en.wikipedia.org" => {
            if segments.len() >= 2 && segments[0] == "wiki" {
                let title = segments[1..].join("/");
                wiki_target(&title)
            } else {
                None
            }
        }
        "arxiv.org" => {
            if segments.len() >= 2 && matches!(segments[0], "abs" | "pdf") {
                arxiv_target(segments[1])
            } else {
                None
            }
        }
        "doi.org" | "dx.doi.org" => {
            if segments.is_empty() {
                None
            } else {
                doi_target(&segments.join("/"))
            }
        }
        _ => None,
    }
}

fn wiki_target(title: &str) -> Option<ResolverTarget> {
    let title = title.trim();
    if title.is_empty() || title.chars().count() > 200 {
        return None;
    }
    Some(ResolverTarget {
        kind: ResolverKind::Wikipedia,
        display: title.to_owned(),
        owner: None,
        repo: None,
    })
}

fn arxiv_target(id: &str) -> Option<ResolverTarget> {
    let id = id
        .trim()
        .trim_end_matches(".pdf")
        .trim_start_matches("arXiv:");
    if !valid_arxiv_id(id) {
        return None;
    }
    Some(ResolverTarget {
        kind: ResolverKind::Arxiv,
        display: id.to_owned(),
        owner: None,
        repo: None,
    })
}

fn doi_target(doi: &str) -> Option<ResolverTarget> {
    let doi = doi.trim();
    if !valid_doi(doi) {
        return None;
    }
    Some(ResolverTarget {
        kind: ResolverKind::Doi,
        display: doi.to_owned(),
        owner: None,
        repo: None,
    })
}

fn package_target(token: &str) -> Option<ResolverTarget> {
    let token = token.trim();
    if !valid_name(token) {
        return None;
    }
    Some(ResolverTarget {
        kind: ResolverKind::Package,
        display: token.to_owned(),
        owner: None,
        repo: None,
    })
}

/// Words that look like `owner/repo` in ordinary prose but are never locators.
const PROSE_SLASH_TOKENS: &[&str] = &[
    "and", "or", "input", "output", "tcp", "udp", "http", "https", "e", "g", "i", "etc", "vs",
    "per", "with",
];

const CODE_HOST_SIGNALS: &[&str] = &[
    "github",
    "gitlab",
    "codeberg",
    "gitea",
    "forgejo",
    "repo",
    "repository",
];

const PACKAGE_SIGNALS: &[&str] = &[
    "crate",
    "crates",
    "package",
    "library",
    "npm",
    "pypi",
    "cargo",
    "dependency",
    "dependencies",
    "install",
];

/// Dotted suffixes that make a token prose, a domain, or a file name rather
/// than a registry package.
const NON_PACKAGE_SUFFIXES: &[&str] = &[
    "com", "org", "net", "io", "dev", "ai", "app", "co", "uk", "us", "edu", "gov", "info", "biz",
    "me", "tv", "js", "ts", "rs", "md", "py", "sh", "html", "css", "json", "yaml", "yml", "toml",
    "g", "i",
];

fn contains_letter(value: &str) -> bool {
    value.chars().any(|ch| ch.is_ascii_alphabetic())
}

fn has_any_signal(lower: &str, signals: &[&str]) -> bool {
    lower
        .split(|ch: char| !ch.is_alphanumeric())
        .any(|word| signals.contains(&word))
}

fn is_prose_slash_token(value: &str) -> bool {
    PROSE_SLASH_TOKENS.contains(&value.to_ascii_lowercase().as_str())
}

/// `owner/repo` is only a code-host locator when it is backticked or the prompt
/// explicitly talks about a code host/repository, and neither side is prose.
fn bare_code_host_allowed(
    owner: &str,
    repo: &str,
    backticked: bool,
    code_host_signal: bool,
) -> bool {
    (backticked || code_host_signal)
        && contains_letter(owner)
        && contains_letter(repo)
        && !is_prose_slash_token(owner)
        && !is_prose_slash_token(repo)
}

/// `v1.2.3`, `1.40`, and similar numeric dotted versions are never packages.
fn is_version_like(token: &str) -> bool {
    let rest = token
        .strip_prefix('v')
        .or_else(|| token.strip_prefix('V'))
        .unwrap_or(token);
    let mut parts = rest.split('.');
    let Some(first) = parts.next() else {
        return false;
    };
    if first.is_empty() || !first.chars().all(|ch| ch.is_ascii_digit()) {
        return false;
    }
    let mut dots = 0;
    for part in parts {
        dots += 1;
        if part.is_empty() || !part.chars().all(|ch| ch.is_ascii_digit()) {
            return false;
        }
    }
    dots >= 1
}

fn has_non_package_suffix(token: &str) -> bool {
    token
        .rsplit('.')
        .next()
        .is_some_and(|suffix| NON_PACKAGE_SUFFIXES.contains(&suffix.to_ascii_lowercase().as_str()))
}

fn package_token_allowed(
    token: &str,
    backticked: bool,
    package_signal: bool,
    code_host_signal: bool,
) -> bool {
    if !contains_letter(token) || is_version_like(token) {
        return false;
    }
    if token.contains('.') {
        // Dotted tokens need a package context even when backticked: `Next.js`
        // and `example.com` are a framework and a domain, not registry names.
        return (backticked || package_signal) && !has_non_package_suffix(token);
    }
    if backticked {
        return true;
    }
    // A bare word needs an explicit registry context; hyphens/underscores alone
    // are ordinary prose.
    (package_signal || code_host_signal) && (token.contains('_') || token.contains('-'))
}

/// Extracts explicit URLs and unambiguous package/repository tokens. Ordinary
/// prose (`and/or`, `input/output`, `TCP/IP`, `1.40`, `Next.js`, `example.com`,
/// `e.g.`) is not a target. Invalid names are ignored. At most four targets are
/// returned in priority order.
pub fn extract_resolver_targets(prompt: &str) -> Vec<ResolverTarget> {
    let mut out = Vec::new();
    let lower = prompt.to_lowercase();
    let code_host_signal = has_any_signal(&lower, CODE_HOST_SIGNALS);
    let package_signal = has_any_signal(&lower, PACKAGE_SIGNALS);

    // Explicit http(s) URLs and `www.` locators always resolve.
    for raw in prompt.split_whitespace() {
        let token = trimmed_token(raw);
        if token.is_empty() {
            continue;
        }
        let candidate = if token.starts_with("www.") {
            format!("https://{token}")
        } else if token.contains("://") {
            token.to_owned()
        } else {
            continue;
        };
        if let Some(target) = target_from_url(&candidate) {
            push_target(&mut out, target);
        }
    }

    let backticked = backticked_tokens(prompt);
    let backticked_set: HashSet<&str> = backticked.iter().map(String::as_str).collect();
    let bare_tokens = prompt
        .split_whitespace()
        .map(trimmed_token)
        .filter(|token| !token.is_empty() && !token.contains("://") && !token.starts_with("www."));
    for raw in backticked.iter().map(String::as_str).chain(bare_tokens) {
        // Sentence punctuation is not part of a locator or package name.
        let token = raw.trim_end_matches('.').trim();
        if token.is_empty() {
            continue;
        }
        let backticked = backticked_set.contains(token);
        if let Some(target) = target_from_url(token) {
            push_target(&mut out, target);
            continue;
        }
        if let Some((owner, repo)) = token.split_once('/') {
            let repo = repo.strip_suffix(".git").unwrap_or(repo);
            if !repo.contains('/')
                && bare_code_host_allowed(owner, repo, backticked, code_host_signal)
                && let Some(target) = code_host_target(ResolverKind::GitHub, &[owner, repo])
            {
                push_target(&mut out, target);
            }
            continue;
        }
        if package_token_allowed(token, backticked, package_signal, code_host_signal)
            && let Some(target) = package_target(token)
        {
            push_target(&mut out, target);
        }
    }

    out.truncate(MAX_RESOLVER_TARGETS);
    out
}

fn backticked_tokens(prompt: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (index, part) in prompt.split('`').enumerate() {
        if index % 2 == 1 {
            let token = part.trim();
            if !token.is_empty() && !token.chars().any(char::is_whitespace) {
                out.push(token.to_owned());
            }
        }
    }
    out
}

fn valid_arxiv_id(value: &str) -> bool {
    let value = value.trim().trim_start_matches("arXiv:");
    if value.is_empty() || value.len() > 64 || value.chars().any(char::is_whitespace) {
        return false;
    }
    if let Some((archive, number)) = value.split_once('/') {
        return !archive.is_empty()
            && archive
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
            && number.len() >= 4
            && number.chars().all(|ch| ch.is_ascii_alphanumeric());
    }
    let Some((prefix, rest)) = value.split_once('.') else {
        return false;
    };
    prefix.len() == 4
        && prefix.chars().all(|ch| ch.is_ascii_digit())
        && !rest.is_empty()
        && rest.chars().all(|ch| ch.is_ascii_digit() || ch == 'v')
}

fn valid_doi(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("10.") else {
        return false;
    };
    let Some((registrant, suffix)) = rest.split_once('/') else {
        return false;
    };
    (4..=9).contains(&registrant.len())
        && registrant.chars().all(|ch| ch.is_ascii_digit())
        && !suffix.is_empty()
        && suffix.chars().count() <= 200
        && suffix
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_' | '(' | ')' | '/'))
}

fn encode_path_segment(value: &str) -> Option<String> {
    let mut url = Url::parse("https://example.invalid/").ok()?;
    url.path_segments_mut().ok()?.pop().push(value);
    let path = url.path().trim_start_matches('/').to_owned();
    (!path.is_empty()).then_some(path)
}

pub fn code_host_url(kind: ResolverKind, owner: &str, repo: &str) -> Option<String> {
    let host = kind.host()?;
    if !valid_name(owner) || !valid_name(repo) {
        return None;
    }
    Some(format!("https://{host}/{owner}/{repo}"))
}

pub fn wikipedia_url(title: &str) -> Option<String> {
    let title = title.trim();
    if title.is_empty() || title.chars().count() > 200 {
        return None;
    }
    Some(format!(
        "https://en.wikipedia.org/wiki/{}",
        encode_path_segment(title)?
    ))
}

pub fn arxiv_url(id: &str) -> Option<String> {
    let id = id.trim().trim_start_matches("arXiv:");
    valid_arxiv_id(id).then(|| format!("https://arxiv.org/abs/{id}"))
}

pub fn doi_url(doi: &str) -> Option<String> {
    let doi = doi.trim();
    valid_doi(doi).then(|| format!("https://doi.org/{doi}"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RegistryKind {
    CratesIo,
    PyPi,
    Npm,
}

impl RegistryKind {
    fn source_kind(self) -> &'static str {
        match self {
            Self::CratesIo => "crates.io",
            Self::PyPi => "PyPI",
            Self::Npm => "npm",
        }
    }
}

fn registry_url(kind: RegistryKind, name: &str) -> Option<String> {
    if !valid_name(name) {
        return None;
    }
    match kind {
        RegistryKind::CratesIo => Some(format!("https://crates.io/api/v1/crates/{name}")),
        RegistryKind::PyPi => Some(format!("https://pypi.org/pypi/{name}/json")),
        RegistryKind::Npm => Some(format!("https://registry.npmjs.org/{name}/latest")),
    }
}

fn registry_kinds(kind: ResolverKind) -> Vec<RegistryKind> {
    match kind {
        ResolverKind::Crate => vec![RegistryKind::CratesIo],
        ResolverKind::PyPI => vec![RegistryKind::PyPi],
        ResolverKind::Npm => vec![RegistryKind::Npm],
        _ => vec![
            RegistryKind::CratesIo,
            RegistryKind::PyPi,
            RegistryKind::Npm,
        ],
    }
}

fn json_body(body: &str) -> Option<serde_json::Value> {
    let start = body.find('{')?;
    let end = body.rfind('}')?;
    if end < start {
        return None;
    }
    serde_json::from_str(&body[start..=end]).ok()
}

fn normalize_repository_url(value: &str) -> Option<String> {
    let mut value = value.trim();
    if value.is_empty() {
        return None;
    }
    if let Some(rest) = value.strip_prefix("git+") {
        value = rest;
    }
    for (prefix, host) in [
        ("github:", "github.com"),
        ("gitlab:", "gitlab.com"),
        ("codeberg:", "codeberg.org"),
    ] {
        if let Some(rest) = value.strip_prefix(prefix) {
            let rest = rest.strip_suffix(".git").unwrap_or(rest);
            return (rest.split('/').count() == 2).then(|| format!("https://{host}/{rest}"));
        }
    }
    let owned;
    if let Some(rest) = value.strip_prefix("git@") {
        owned = format!("https://{}", rest.replacen(':', "/", 1));
        value = &owned;
    } else if let Some(rest) = value.strip_prefix("ssh://") {
        let rest = rest.strip_prefix("git@").unwrap_or(rest);
        owned = format!("https://{}", rest.replacen(':', "/", 1));
        value = &owned;
    } else if let Some(rest) = value.strip_prefix("git://") {
        owned = format!("https://{rest}");
        value = &owned;
    } else {
        owned = value.to_owned();
        value = &owned;
    }
    let value = value.strip_suffix(".git").unwrap_or(value);
    let mut url = Url::parse(value).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    url.set_fragment(None);
    Some(url.to_string())
}

/// Parses the registry body and returns a validated repository/homepage URL.
/// Surrounding prose is tolerated by slicing the first `{` to the last `}`.
fn parse_registry_repository(kind: RegistryKind, body: &str) -> Option<String> {
    if let Some(repository) = parse_registry_json(kind, body) {
        return Some(repository);
    }
    // The 4,000-character batch-fetch projection can truncate the registry
    // JSON before its outer brace. The repository/homepage fields are near the
    // start, so fall back to a bounded field scan rather than losing the
    // deterministic target entirely.
    fallback_registry_repository(kind, body)
}

fn parse_registry_json(kind: RegistryKind, body: &str) -> Option<String> {
    let value = json_body(body)?;
    let candidates: Vec<&str> = match kind {
        RegistryKind::CratesIo => {
            let krate = value.get("crate")?;
            [krate.get("repository"), krate.get("homepage")]
                .into_iter()
                .flatten()
                .filter_map(serde_json::Value::as_str)
                .collect()
        }
        RegistryKind::PyPi => {
            let info = value.get("info")?;
            let mut out = Vec::new();
            if let Some(urls) = info.get("project_urls") {
                match urls {
                    serde_json::Value::Object(map) => {
                        for key in ["Source", "Repository", "Code", "Homepage", "Home"] {
                            if let Some(url) = map.get(key).and_then(serde_json::Value::as_str) {
                                out.push(url);
                            }
                        }
                        for url in map.values().filter_map(serde_json::Value::as_str) {
                            out.push(url);
                        }
                    }
                    serde_json::Value::Array(items) => {
                        out.extend(items.iter().filter_map(serde_json::Value::as_str));
                    }
                    _ => {}
                }
            }
            if let Some(home) = info.get("home_page").and_then(serde_json::Value::as_str) {
                out.push(home);
            }
            out
        }
        RegistryKind::Npm => {
            let repository = value.get("repository")?;
            let url = match repository {
                serde_json::Value::String(url) => Some(url.as_str()),
                serde_json::Value::Object(map) => {
                    map.get("url").and_then(serde_json::Value::as_str)
                }
                _ => None,
            };
            url.into_iter().collect()
        }
    };
    candidates.into_iter().find_map(normalize_repository_url)
}

fn fallback_registry_repository(kind: RegistryKind, body: &str) -> Option<String> {
    match kind {
        RegistryKind::CratesIo => extract_json_string(body, "repository")
            .or_else(|| extract_json_string(body, "homepage")),
        RegistryKind::PyPi => extract_json_string(body, "home_page")
            .or_else(|| extract_json_string(body, "Source"))
            .or_else(|| extract_json_string(body, "Repository"))
            .or_else(|| extract_json_string(body, "Homepage"))
            .or_else(|| first_http_url(body)),
        RegistryKind::Npm => extract_nested_json_string(body, "repository", "url")
            .or_else(|| extract_json_string(body, "homepage")),
    }
}

/// Finds the first quoted string value for a JSON key. Tolerates truncated
/// surrounding JSON and returns the raw value; URL validation happens later.
fn extract_json_string(body: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let start = body.find(&needle)? + needle.len();
    let rest = &body[start..];
    let colon = rest.find(':')?;
    let rest = &rest[colon + 1..];
    let quote = rest.find('"')?;
    let mut value = String::new();
    let mut chars = rest[quote + 1..].chars();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => return Some(value),
            '\\' => {
                if let Some(next) = chars.next() {
                    value.push(next);
                }
            }
            _ => value.push(ch),
        }
    }
    None
}

fn extract_nested_json_string(body: &str, outer: &str, inner: &str) -> Option<String> {
    let needle = format!("\"{outer}\"");
    let start = body.find(&needle)?;
    extract_json_string(&body[start..], inner)
}

fn first_http_url(body: &str) -> Option<String> {
    let start = body.find("https://").or_else(|| body.find("http://"))?;
    let rest = &body[start..];
    let end = rest
        .find(|ch: char| ch == '"' || ch == '\\' || ch.is_whitespace())
        .unwrap_or(rest.len());
    Some(rest[..end].to_owned())
}

fn evidence_id(url: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(canonical_key(url).as_bytes());
    let digest = hasher.finalize();
    let hex: String = digest
        .iter()
        .take(8)
        .map(|byte| format!("{:02x}", *byte))
        .collect();
    format!("rsv_{hex}")
}

fn resolved_evidence(
    url: &str,
    title: String,
    snippet: String,
    source_kind: &str,
    evidence_role: &str,
) -> Option<Evidence> {
    let parsed = Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return None;
    }
    let canonical = canonical_url(url)?;
    let domain = parsed
        .host_str()
        .unwrap_or_default()
        .trim_start_matches("www.")
        .to_ascii_lowercase();
    let mut metadata = eggui_integrations::eggsearch::EvidenceMetadata {
        domain,
        evidence_role: evidence_role.to_owned(),
        source_kind: source_kind.to_owned(),
        authority: "high".into(),
        confidence: "high".into(),
        relevance: "strong".into(),
        ..Default::default()
    };
    metadata
        .quality_reasons
        .push("deterministic_resolver".into());
    Some(Evidence {
        id: evidence_id(&canonical),
        title,
        url: canonical,
        snippet,
        excerpts: Vec::new(),
        trust: "external_untrusted".into(),
        fetched: false,
        content_snapshot: None,
        snapshot_sha256: None,
        fetched_at_ms: None,
        metadata,
    })
}

fn target_url(target: &ResolverTarget) -> Option<String> {
    match target.kind {
        kind if kind.is_code_host() => {
            code_host_url(kind, target.owner.as_deref()?, target.repo.as_deref()?)
        }
        ResolverKind::Wikipedia => wikipedia_url(&target.display),
        ResolverKind::Arxiv => arxiv_url(&target.display),
        ResolverKind::Doi => doi_url(&target.display),
        _ => None,
    }
}

fn reference_source_kind(kind: ResolverKind) -> &'static str {
    match kind {
        ResolverKind::Wikipedia => "reference",
        ResolverKind::Arxiv | ResolverKind::Doi => "reference",
        _ => "reference",
    }
}

/// Resolves validated targets to deterministic URLs. Registry lookups reuse the
/// Eggsearch batch-fetch transport. A failure is a warning, never a hard error.
pub async fn resolve_targets(
    client: &EggsearchClient,
    targets: &[ResolverTarget],
    focus: &str,
) -> ResolverOutcome {
    resolve_targets_with_hosts(client, targets, focus, &[]).await
}

/// Same as [`resolve_targets`], with owner-configured extra resolver hosts.
pub async fn resolve_targets_with_hosts(
    client: &EggsearchClient,
    targets: &[ResolverTarget],
    focus: &str,
    extra_hosts: &[String],
) -> ResolverOutcome {
    let mut outcome = ResolverOutcome::default();
    for target in targets {
        match tokio::time::timeout(
            RESOLVER_TIMEOUT,
            resolve_one(client, target, focus, extra_hosts),
        )
        .await
        {
            Ok(Ok(Some(evidence))) => {
                if target.kind.is_code_host() || target.kind.is_package() {
                    outcome.multi_artifact = true;
                }
                outcome.evidence.push(evidence);
            }
            Ok(Ok(None)) => outcome.warnings.push(format!(
                "{}: no usable repository reference.",
                target.display
            )),
            Ok(Err(message)) => outcome
                .warnings
                .push(format!("{}: {message}", target.display)),
            Err(_) => outcome
                .warnings
                .push(format!("{}: resolver timed out.", target.display)),
        }
    }
    outcome
}

async fn resolve_one(
    client: &EggsearchClient,
    target: &ResolverTarget,
    focus: &str,
    extra_hosts: &[String],
) -> Result<Option<Evidence>, String> {
    if let Some(url) = target_url(target) {
        let (title, snippet, source_kind, evidence_role) = match target.kind {
            kind if kind.is_code_host() => (
                format!("{} repository", target.display),
                format!("Resolved code-host locator for {}.", target.display),
                "code_host",
                "primary_source",
            ),
            ResolverKind::Wikipedia => (
                format!("Wikipedia: {}", target.display),
                format!("Resolved encyclopedia entry for {}.", target.display),
                "reference",
                "reference",
            ),
            ResolverKind::Arxiv => (
                format!("arXiv: {}", target.display),
                format!("Resolved preprint record for {}.", target.display),
                "reference",
                "primary_source",
            ),
            ResolverKind::Doi => (
                format!("DOI: {}", target.display),
                format!("Resolved DOI record for {}.", target.display),
                "reference",
                "primary_source",
            ),
            _ => (
                target.display.clone(),
                String::new(),
                reference_source_kind(target.kind),
                "reference",
            ),
        };
        return Ok(resolved_evidence(
            &url,
            title,
            snippet,
            source_kind,
            evidence_role,
        ));
    }

    let kinds = registry_kinds(target.kind);
    let urls: Vec<String> = kinds
        .iter()
        .filter_map(|kind| registry_url(*kind, &target.display))
        .collect();
    if urls.is_empty() {
        return Ok(None);
    }
    let focus: String = focus.chars().take(300).collect();
    let documents = client
        .batch_fetch(&urls, &focus)
        .await
        .map_err(|_| "registry lookup failed.".to_string())?;
    let by_url: HashMap<String, &eggui_integrations::eggsearch::FetchedDocument> = documents
        .iter()
        .map(|document| (canonical_key(&document.url), document))
        .collect();
    let mut rejected_host: Option<String> = None;
    for kind in kinds {
        let Some(url) = registry_url(kind, &target.display) else {
            continue;
        };
        let Some(document) = by_url.get(&canonical_key(&url)) else {
            continue;
        };
        if let Some(repository) = parse_registry_repository(kind, &document.text) {
            if !resolver_host_allowed(&repository, extra_hosts) {
                rejected_host.get_or_insert_with(|| {
                    Url::parse(&repository)
                        .ok()
                        .and_then(|url| url.host_str().map(str::to_owned))
                        .unwrap_or_default()
                });
                continue;
            }
            return Ok(resolved_evidence(
                &repository,
                format!("{} · {}", target.display, kind.source_kind()),
                format!("Resolved from {}: {}", kind.source_kind(), repository),
                "registry",
                "primary_source",
            ));
        }
    }
    if let Some(host) = rejected_host {
        return Err(format!(
            "registry host {host} is not in the resolver allowlist."
        ));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eggui_integrations::eggsearch::resolve_capabilities;

    #[allow(clippy::too_many_arguments)]
    fn card(
        id: &str,
        title: &str,
        url: &str,
        snippet: &str,
        relevance: &str,
        confidence: &str,
        authority: &str,
        source_kind: &str,
    ) -> Evidence {
        Evidence {
            id: id.into(),
            title: title.into(),
            url: url.into(),
            snippet: snippet.into(),
            excerpts: vec![],
            trust: "external_untrusted".into(),
            fetched: false,
            content_snapshot: None,
            snapshot_sha256: None,
            fetched_at_ms: None,
            metadata: eggui_integrations::eggsearch::EvidenceMetadata {
                domain: Url::parse(url)
                    .ok()
                    .and_then(|parsed| parsed.host_str().map(str::to_owned))
                    .unwrap_or_default(),
                relevance: relevance.into(),
                confidence: confidence.into(),
                authority: authority.into(),
                source_kind: source_kind.into(),
                ..Default::default()
            },
        }
    }

    #[test]
    fn readiness_cache_keeps_recent_success_and_expires_to_unavailable() {
        let mut cache = EggsearchReadiness::default();
        assert_eq!(cache.state(1_000), "unavailable");
        assert!(!cache.is_ready(1_000));

        cache.record_success(
            EggsearchInfo {
                server_name: "eggsearch".into(),
                server_version: "0.4.5".into(),
                protocol: "2025-03-26".into(),
                tools: vec![
                    "web_search".into(),
                    "fetch".into(),
                    "research_search".into(),
                    "knowledge_brief".into(),
                ],
                capabilities: resolve_capabilities(&[
                    "web_search".into(),
                    "fetch".into(),
                    "research_search".into(),
                    "knowledge_brief".into(),
                ]),
            },
            1_000,
        );
        assert_eq!(cache.state(1_000), "ready");
        assert!(cache.is_ready(1_000));

        cache.record_failure("probe timed out", 2_000);
        assert_eq!(cache.state(2_000), "cached");
        assert!(cache.is_ready(2_000));
        assert_eq!(cache.cache_age_ms(2_000), Some(1_000));

        assert_eq!(cache.state(READINESS_CACHE_TTL_MS + 1_001), "degraded");
        assert!(!cache.is_ready(READINESS_CACHE_TTL_MS + 1_001));
        assert_eq!(
            cache.tools.len(),
            4,
            "a failed probe never clears last success"
        );
        assert!(cache.capabilities.required());
        assert!(cache.capabilities.knowledge_brief);
        assert!(cache.capabilities.deep_research());
    }

    #[test]
    fn unlisted_fetch_accepts_public_urls_and_refuses_private_or_special_hosts() {
        assert!(unlisted_fetch_url_allowed("https://example.com/public"));
        assert!(!unlisted_fetch_url_allowed("file:///etc/passwd"));
        assert!(!unlisted_fetch_url_allowed("http://127.0.0.1:8080/"));
        assert!(!unlisted_fetch_url_allowed("http://10.0.0.2/"));
        assert!(!unlisted_fetch_url_allowed("http://[::1]/"));
        assert!(!unlisted_fetch_url_allowed("http://[fc00::1]/"));
        assert!(!unlisted_fetch_url_allowed("http://service.local/"));
        assert!(!unlisted_fetch_url_allowed("http://user:pass@example.com/"));
    }

    #[test]
    fn weak_only_filter_outcome_is_capped_at_three_cards() {
        let items = (0..8)
            .map(|index| {
                let url = format!("https://weak-{index}.example/post");
                card(
                    &format!("weak-{index}"),
                    "weak source",
                    &url,
                    "low confidence item",
                    "weak",
                    "low",
                    "unknown",
                    "web",
                )
            })
            .collect();
        let outcome = filter_evidence(items, None, 8);
        assert!(outcome.kept.is_empty());
        assert_eq!(outcome.degraded.len(), 3);
        assert_eq!(outcome.trace.total, 8);
        assert_eq!(outcome.trace.kept, 0);
        assert_eq!(outcome.trace.dropped, 8);
        assert!(outcome.degraded.iter().all(is_weak));
    }

    #[test]
    fn standard_and_thorough_budgets_satisfy_the_arithmetic_invariant() {
        let standard = ResearchBudget::standard(Duration::from_secs(180));
        let thorough = ResearchBudget::thorough(Duration::from_secs(600));
        for budget in [standard, thorough] {
            assert!(
                budget.provider_requests >= budget.tool_calls + budget.reserved_finalization,
                "{:?} violates provider_requests >= tool_calls + reserved_finalization",
                budget.tier
            );
        }
        assert_eq!(standard.provider_requests, 16);
        assert_eq!(standard.tool_calls, 14);
        assert_eq!(standard.searches, 6);
        assert_eq!(standard.fetches, 8);
        assert_eq!(standard.reserved_finalization, 2);
        assert_eq!(standard.subagent_share, 4);
        assert_eq!(standard.max_results, 8);
        assert_eq!(standard.excerpt_count, 2);
        assert_eq!(thorough.provider_requests, 60);
        assert_eq!(thorough.tool_calls, 50);
        assert_eq!(thorough.searches, 20);
        assert_eq!(thorough.fetches, 30);
        assert_eq!(thorough.subagent_share, 12);
        assert_eq!(thorough.max_results, 10);
        assert_eq!(thorough.excerpt_count, 3);
    }

    #[test]
    fn allows_tools_stops_at_the_provider_and_tool_boundaries() {
        let budget = ResearchBudget::standard(Duration::from_secs(180));
        assert!(budget.allows_tools(0, 0));
        // Reserved finalization requests are never available to tools.
        assert!(budget.allows_tools(13, 0));
        assert!(!budget.allows_tools(14, 0));
        assert!(!budget.allows_tools(15, 0));
        assert!(budget.allows_tools(0, 13));
        assert!(!budget.allows_tools(0, 14));
        assert!(!budget.allows_tools(14, 14));
    }

    #[test]
    fn escalation_is_a_single_step_to_thorough_values() {
        let standard = ResearchBudget::standard(Duration::from_secs(180));
        let escalated = standard.escalated();
        assert_eq!(escalated.tier, SearchTier::Thorough);
        assert_eq!(escalated.provider_requests, 60);
        assert_eq!(escalated.tool_calls, 50);
        assert_eq!(escalated.searches, 20);
        assert_eq!(escalated.fetches, 30);
        assert_eq!(escalated.reserved_finalization, 2);
        assert_eq!(escalated.subagent_share, 12);
        assert_eq!(escalated.max_results, 10);
        assert_eq!(escalated.excerpt_count, 3);
        assert_eq!(escalated.deadline, standard.deadline);
        // Thorough cannot escalate again.
        assert_eq!(escalated.escalated(), escalated);
        assert_eq!(SearchTier::parse("  THOROUGH "), Some(SearchTier::Thorough));
        assert_eq!(SearchTier::parse("standard"), Some(SearchTier::Standard));
        assert_eq!(SearchTier::parse("fast"), None);
        assert_eq!(SearchTier::Standard.as_str(), "standard");
    }

    #[test]
    fn budget_clock_reports_synthesis_and_deadline_boundaries() {
        let clock = BudgetClock::new(Duration::from_secs(100));
        assert!(!clock.expired());
        assert!(!clock.synthesis_due());
        assert!(clock.remaining() <= Duration::from_secs(100));
        let mut extended = BudgetClock::new(Duration::from_secs(10));
        extended.extend(Duration::from_secs(30));
        assert!(extended.remaining() > Duration::from_secs(20));
        let mut expired = BudgetClock::new(Duration::ZERO);
        assert!(expired.expired());
        assert!(expired.synthesis_due());
        expired.extend(Duration::from_secs(60));
        assert!(!expired.expired());
    }

    #[test]
    fn filter_keeps_the_exact_target_and_drops_the_measured_noise() {
        let items = vec![
            card(
                "a",
                "cargo-cleanme",
                "https://docs.rs/cargo-cleanme/latest/cargo_cleanme/",
                "Clean Cargo build artifacts.",
                "strong",
                "high",
                "high",
                "reference",
            ),
            card(
                "b",
                "cargo-clean",
                "https://github.com/example/cargo-clean",
                "Clean build output.",
                "medium",
                "medium",
                "medium",
                "code_host",
            ),
            card(
                "c",
                "cleanme",
                "https://github.com/example/cleanme",
                "A generic cleanup helper.",
                "medium",
                "medium",
                "medium",
                "code_host",
            ),
            card(
                "d",
                "cargo-cleaner",
                "https://gitlab.com/example/cargo-cleaner",
                "Another cleanup helper.",
                "medium",
                "medium",
                "medium",
                "code_host",
            ),
            card(
                "e",
                "clean-me",
                "https://github.com/example/clean-me",
                "Yet another helper.",
                "medium",
                "medium",
                "medium",
                "code_host",
            ),
            card(
                "f",
                "tokio",
                "https://docs.rs/tokio/latest/tokio/",
                "Async runtime documentation.",
                "strong",
                "high",
                "high",
                "reference",
            ),
            card(
                "g",
                "serde",
                "https://docs.rs/serde/latest/serde/",
                "Serialization documentation.",
                "strong",
                "high",
                "high",
                "reference",
            ),
            card(
                "h",
                "anyhow",
                "https://docs.rs/anyhow/latest/anyhow/",
                "Error handling documentation.",
                "strong",
                "high",
                "high",
                "reference",
            ),
            card(
                "i",
                "random blog",
                "https://unknown.example/post",
                "Weak unknown card.",
                "weak",
                "low",
                "unknown",
                "web",
            ),
            card(
                "j",
                "another blog",
                "https://other.example/post",
                "Weak unknown card.",
                "weak",
                "low",
                "unknown",
                "web",
            ),
        ];
        let outcome = filter_evidence(items, Some("cargo-cleanme"), 8);
        assert!(outcome.exact_target);
        assert_eq!(outcome.kept.len(), 3, "exact plus two labelled fallbacks");
        assert!(outcome.kept[0].url.contains("cargo-cleanme"));
        assert!(
            outcome.kept[1..].iter().all(|ev| ev
                .metadata
                .quality_reasons
                .iter()
                .any(|r| r == "lookalike"))
        );
        assert_eq!(outcome.trace.total, 10);
        assert_eq!(outcome.trace.kept, 3);
        assert_eq!(outcome.trace.dropped, 7);
        let reason = |name: &str| {
            outcome
                .trace
                .reasons
                .iter()
                .find(|(reason, _)| reason == name)
                .map(|(_, count)| *count)
                .unwrap_or(0)
        };
        assert_eq!(reason("weak"), 2);
        assert_eq!(reason("lookalike"), 5);
        assert!(reason("lookalike_kept") == 2);
        assert!(!outcome.kept.is_empty(), "never return a silent empty list");
    }

    #[test]
    fn filter_falls_back_when_nothing_survives() {
        let empty = filter_evidence(Vec::new(), Some("cargo-cleanme"), 8);
        assert!(empty.kept.is_empty());
        assert_eq!(empty.trace.total, 0);

        let items = vec![
            card(
                "a",
                "one",
                "https://unknown.example/a",
                "weak",
                "weak",
                "low",
                "unknown",
                "web",
            ),
            card(
                "b",
                "two",
                "https://unknown.example/b",
                "weak",
                "weak",
                "low",
                "unknown",
                "web",
            ),
        ];
        let outcome = filter_evidence(items, Some("cargo-cleanme"), 8);
        assert!(
            outcome.kept.is_empty(),
            "weak cards are never resurrected as a fallback"
        );
        assert_eq!(outcome.trace.dropped, 2);
        assert!(
            !outcome
                .trace
                .reasons
                .iter()
                .any(|(reason, _)| reason == "all_dropped_fallback")
        );
    }

    #[test]
    fn filter_never_resurrects_blocklisted_or_weak_cards() {
        let items = vec![
            card(
                "a",
                "pinterest",
                "https://www.pinterest.com/pin/1",
                "lookalike",
                "strong",
                "high",
                "high",
                "web",
            ),
            card(
                "b",
                "quora",
                "https://quora.com/what-is-cargo",
                "lookalike",
                "strong",
                "high",
                "high",
                "web",
            ),
            card(
                "c",
                "weak blog",
                "https://unknown.example/c",
                "weak",
                "weak",
                "low",
                "unknown",
                "web",
            ),
        ];
        let outcome = filter_evidence(items, Some("cargo-cleanme"), 8);
        assert!(outcome.kept.is_empty());
        assert_eq!(outcome.trace.dropped, 3);
        let reasons: Vec<_> = outcome
            .trace
            .reasons
            .iter()
            .map(|(reason, _)| reason.as_str())
            .collect();
        assert!(reasons.contains(&"blocklist"));
        assert!(reasons.contains(&"weak"));
        assert!(!reasons.contains(&"all_dropped_fallback"));
    }

    #[test]
    fn filter_dedupes_canonical_urls_and_enforces_domain_diversity() {
        let items = vec![
            card(
                "a",
                "tokio",
                "https://docs.rs/tokio/latest/#intro",
                "one",
                "strong",
                "high",
                "high",
                "reference",
            ),
            card(
                "b",
                "tokio",
                "https://docs.rs/tokio/latest/",
                "duplicate",
                "strong",
                "high",
                "high",
                "reference",
            ),
            card(
                "c",
                "serde",
                "https://docs.rs/serde/latest/",
                "two",
                "strong",
                "high",
                "high",
                "reference",
            ),
            card(
                "d",
                "anyhow",
                "https://docs.rs/anyhow/latest/",
                "three",
                "strong",
                "high",
                "high",
                "reference",
            ),
            card(
                "e",
                "reqwest",
                "https://docs.rs/reqwest/latest/",
                "four",
                "strong",
                "high",
                "high",
                "reference",
            ),
            card(
                "f",
                "axum",
                "https://docs.rs/axum/latest/",
                "five",
                "strong",
                "high",
                "high",
                "reference",
            ),
        ];
        let outcome = filter_evidence(items, None, 8);
        assert_eq!(outcome.kept.len(), 4, "official cap is four per domain");
        let reasons: Vec<_> = outcome
            .trace
            .reasons
            .iter()
            .map(|(reason, _)| reason.as_str())
            .collect();
        assert!(reasons.contains(&"duplicate"));
        assert!(reasons.contains(&"domain_diversity"));
    }

    #[test]
    fn query_portfolio_is_bounded_and_adds_the_docs_variant() {
        let portfolio = query_portfolio("how to use cargo-cleanme", Some("cargo-cleanme"));
        assert!((1..=3).contains(&portfolio.len()));
        assert_eq!(portfolio.len(), 3);
        assert_eq!(portfolio[0].query, "how to use cargo-cleanme");
        assert!(
            portfolio
                .iter()
                .any(|options| options.intent.as_deref() == Some("docs"))
        );
        assert!(portfolio.iter().any(|options| {
            options
                .include_domains
                .iter()
                .any(|domain| domain == "docs.rs")
        }));

        let single = query_portfolio("tokio", None);
        assert_eq!(single.len(), 1);
        assert_eq!(single[0].query, "tokio");
        assert!(query_portfolio("   ", None).is_empty());
    }

    #[test]
    fn quoted_target_extracts_an_unambiguous_token() {
        assert_eq!(
            quoted_target("review `cargo-cleanme` please"),
            Some("cargo-cleanme".into())
        );
        assert_eq!(
            quoted_target("review \"cargo-cleanme\" please"),
            Some("cargo-cleanme".into())
        );
        assert_eq!(quoted_target("review `two words`"), None);
        assert_eq!(quoted_target("no quotes here"), None);
    }

    #[test]
    fn resolver_extraction_accepts_packages_repositories_and_urls() {
        let targets = extract_resolver_targets("review our cargo-cleanme github project");
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].kind, ResolverKind::Package);
        assert_eq!(targets[0].display, "cargo-cleanme");

        let targets = extract_resolver_targets(
            "compare dbowm91/cargo-cleanme with https://github.com/foo/bar and https://gitlab.com/baz/qux",
        );
        assert!(targets.iter().any(|target| {
            target.kind == ResolverKind::GitHub
                && target.display == "dbowm91/cargo-cleanme"
                && target.owner.as_deref() == Some("dbowm91")
        }));
        assert!(
            targets.iter().any(|target| {
                target.kind == ResolverKind::GitHub && target.display == "foo/bar"
            })
        );
        assert!(
            targets.iter().any(|target| {
                target.kind == ResolverKind::GitLab && target.display == "baz/qux"
            })
        );

        let targets =
            extract_resolver_targets("look at https://codeberg.org/alice/tool.rs and `serde_json`");
        assert!(
            targets
                .iter()
                .any(|target| target.kind == ResolverKind::Codeberg)
        );
        assert!(
            targets.iter().any(
                |target| target.kind == ResolverKind::Package && target.display == "serde_json"
            )
        );
    }

    #[test]
    fn resolver_extraction_ignores_invalid_names() {
        let targets = extract_resolver_targets(
            "bad//name https://example.com/not-a-code-host a..b -leading https://github.com/owner",
        );
        assert!(
            targets.iter().all(|target| target.display != "a..b"
                && target.display != "-leading"
                && target.display != "bad//name"),
            "invalid names must be ignored: {targets:?}"
        );
        assert!(extract_resolver_targets("").is_empty());
        assert!(extract_resolver_targets("just ordinary words").is_empty());
        let long = "x".repeat(200);
        assert!(extract_resolver_targets(&long).is_empty());
    }

    #[test]
    fn resolver_extraction_rejects_ordinary_prose() {
        for prompt in [
            "compare the input and/or output",
            "use input/output redirection",
            "debug TCP/IP settings",
            "upgrade from 1.40 to 2.0",
            "read about Next.js routing",
            "visit example.com for details",
            "use e.g. the first option",
            "the i.e. second option, etc.",
            "network vs disk per request",
        ] {
            let targets = extract_resolver_targets(prompt);
            assert!(
                targets.is_empty(),
                "prose must not become a resolver target: {prompt} -> {targets:?}"
            );
        }
    }

    #[test]
    fn resolver_extraction_requires_context_for_bare_locators() {
        // No code-host/repository signal: a bare owner/repo stays prose.
        assert!(extract_resolver_targets("dbowm91/cargo-cleanme").is_empty());
        // With a repository signal the locator resolves.
        let targets = extract_resolver_targets("review the dbowm91/cargo-cleanme repo");
        assert!(targets.iter().any(|target| {
            target.kind == ResolverKind::GitHub && target.display == "dbowm91/cargo-cleanme"
        }));
        // Backticks are an explicit locator even without a signal.
        let targets =
            extract_resolver_targets("compare `dbowm91/cargo-cleanme` with `dbowm91/other`");
        assert_eq!(targets.len(), 2);
        assert!(
            targets
                .iter()
                .all(|target| target.kind == ResolverKind::GitHub)
        );
        // Prose tokens are rejected even when a signal is present.
        assert!(
            extract_resolver_targets("repository input/output and/or TCP/IP").is_empty(),
            "prose slash tokens stay prose"
        );
    }

    #[test]
    fn resolver_extraction_keeps_repo_review_packages_and_explicit_urls() {
        // The live repo-review shape still yields the package target.
        let targets = extract_resolver_targets("review our cargo-cleanme github project");
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].kind, ResolverKind::Package);
        assert_eq!(targets[0].display, "cargo-cleanme");

        // An explicit GitHub URL resolves without any surrounding signal.
        let targets = extract_resolver_targets("look at https://github.com/acme/cargo-cleanme");
        assert!(targets.iter().any(|target| {
            target.kind == ResolverKind::GitHub
                && target.owner.as_deref() == Some("acme")
                && target.repo.as_deref() == Some("cargo-cleanme")
        }));

        // A backticked bare token resolves; a backticked dotted name too.
        let targets = extract_resolver_targets("install `tokio` and `serde_json`");
        assert!(targets.iter().any(|target| {
            target.kind == ResolverKind::Package && target.display == "serde_json"
        }));
        assert!(
            targets
                .iter()
                .any(|target| target.kind == ResolverKind::Package && target.display == "tokio")
        );

        // A package signal is enough for a bare hyphenated name.
        let targets = extract_resolver_targets("is the cargo-cleanme crate maintained?");
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].display, "cargo-cleanme");
    }

    #[test]
    fn resolved_target_hint_only_narrows_a_single_resolved_target() {
        let one = vec![ResolverTarget {
            kind: ResolverKind::Package,
            display: "cargo-cleanme".into(),
            owner: None,
            repo: None,
        }];
        let mut outcome = ResolverOutcome::default();
        assert_eq!(resolved_target_hint(&one, &outcome), None);
        outcome.evidence.push(
            resolved_evidence(
                "https://github.com/dbowm91/cargo-cleanme",
                "cargo-cleanme".into(),
                String::new(),
                "registry",
                "primary_source",
            )
            .unwrap(),
        );
        assert_eq!(
            resolved_target_hint(&one, &outcome).as_deref(),
            Some("cargo-cleanme")
        );

        let two = vec![
            one[0].clone(),
            ResolverTarget {
                kind: ResolverKind::GitHub,
                display: "acme/other".into(),
                owner: Some("acme".into()),
                repo: Some("other".into()),
            },
        ];
        assert_eq!(
            resolved_target_hint(&two, &outcome),
            None,
            "multi-target prompts are never narrowed to one entity"
        );

        let mut failed = ResolverOutcome::default();
        failed.warnings.push("no evidence".into());
        assert_eq!(resolved_target_hint(&one, &failed), None);
    }

    #[test]
    fn portfolio_preserves_the_variant_domain_filter() {
        let target = ResolverTarget {
            kind: ResolverKind::Package,
            display: "cargo-cleanme".into(),
            owner: None,
            repo: None,
        };
        let portfolio = query_portfolio("how to use cargo-cleanme", Some(&target.display));
        let docs_variant = portfolio
            .iter()
            .find(|options| {
                options
                    .include_domains
                    .iter()
                    .any(|domain| domain == "docs.rs")
            })
            .expect("domain-filtered variant");
        assert_eq!(
            docs_variant.include_domains,
            vec![
                "crates.io".to_owned(),
                "docs.rs".to_owned(),
                "github.com".to_owned()
            ]
        );
        // The server keeps the variant's own domains when applying base
        // freshness/size options.
        let mut applied = docs_variant.clone();
        applied.freshness = Some("month".into());
        applied.max_results = Some(8);
        assert_eq!(applied.include_domains, docs_variant.include_domains);
        assert_eq!(
            applied.include_domains,
            vec!["crates.io", "docs.rs", "github.com"]
        );
    }

    #[test]
    fn context_size_maps_to_tier_bounded_caps() {
        let standard = ResearchBudget::standard(Duration::from_secs(180));
        let thorough = ResearchBudget::thorough(Duration::from_secs(600));
        assert_eq!(context_size_caps("low", &standard), Some((4, 1)));
        assert_eq!(context_size_caps("MEDIUM", &standard), Some((8, 2)));
        assert_eq!(context_size_caps("high", &standard), Some((8, 2)));
        assert_eq!(
            context_size_caps("high", &thorough),
            Some((MAX_RESULTS_CAP, MAX_EXCERPTS_CAP))
        );
        assert_eq!(context_size_caps("huge", &standard), None);
        assert_eq!(context_size_caps("", &standard), None);
    }

    #[test]
    fn resolver_hosts_are_allowlisted_and_extendable() {
        assert!(resolver_host_allowed("https://github.com/foo/bar", &[]));
        assert!(resolver_host_allowed(
            "https://en.wikipedia.org/wiki/Rust",
            &[]
        ));
        assert!(!resolver_host_allowed(
            "https://random.example/project",
            &[]
        ));
        assert!(!resolver_host_allowed("not a url", &[]));
        let extra = vec!["example.com".to_owned()];
        assert!(resolver_host_allowed("https://example.com/project", &extra));
        assert!(resolver_host_allowed(
            "https://docs.example.com/project",
            &extra
        ));
        assert!(!resolver_host_allowed(
            "https://evil-example.com/project",
            &extra
        ));

        assert!(valid_resolver_host("example.com"));
        assert!(valid_resolver_host("Docs.Example.com."));
        assert!(!valid_resolver_host("http://example.com"));
        assert!(!valid_resolver_host("example.com/path"));
        assert!(!valid_resolver_host("-example.com"));
        assert!(!valid_resolver_host("localhost"));
        assert!(!valid_resolver_host(&format!(
            "{}.com",
            "a".repeat(MAX_RESOLVER_HOST_CHARS)
        )));
    }

    #[test]
    fn registry_json_parsers_extract_repository_urls() {
        let crates = r#"{"crate":{"repository":"https://github.com/dbowm91/cargo-cleanme","homepage":null}}"#;
        assert_eq!(
            parse_registry_repository(RegistryKind::CratesIo, crates).as_deref(),
            Some("https://github.com/dbowm91/cargo-cleanme")
        );
        let crates_home = r#"Here is the record: {"crate":{"repository":null,"homepage":"https://example.com/project"}} thanks"#;
        assert_eq!(
            parse_registry_repository(RegistryKind::CratesIo, crates_home).as_deref(),
            Some("https://example.com/project")
        );
        let pypi = r#"{"info":{"home_page":null,"project_urls":{"Source":"https://github.com/foo/bar","Docs":"https://bar.readthedocs.io"}}}"#;
        assert_eq!(
            parse_registry_repository(RegistryKind::PyPi, pypi).as_deref(),
            Some("https://github.com/foo/bar")
        );
        let pypi_home = r#"{"info":{"home_page":"https://example.com/", "project_urls":{}}}"#;
        assert_eq!(
            parse_registry_repository(RegistryKind::PyPi, pypi_home).as_deref(),
            Some("https://example.com/")
        );
        let npm = r#"{"repository":{"type":"git","url":"git+https://github.com/foo/bar.git"},"name":"bar"}"#;
        assert_eq!(
            parse_registry_repository(RegistryKind::Npm, npm).as_deref(),
            Some("https://github.com/foo/bar")
        );
        assert_eq!(
            parse_registry_repository(RegistryKind::Npm, "not json"),
            None
        );
        assert_eq!(parse_registry_repository(RegistryKind::Npm, "{}"), None);
    }

    #[test]
    fn truncated_registry_json_still_yields_the_repository_url() {
        let crates = r#"{"crate":{"id":"cargo-cleanme","repository":"https://github.com/dbowm91/cargo-cleanme","homepage":"https://github.com/dbowm91/cargo-cleanme"},"versions":[{"id":1"#;
        assert_eq!(
            parse_registry_repository(RegistryKind::CratesIo, crates).as_deref(),
            Some("https://github.com/dbowm91/cargo-cleanme")
        );
        let pypi = r#"{"info":{"home_page":"https://example.com/project","project_urls":{"Source":"https://github.com/example/project"},"name":"x"#;
        assert_eq!(
            parse_registry_repository(RegistryKind::PyPi, pypi).as_deref(),
            Some("https://example.com/project")
        );
        let npm =
            r#"{"repository":{"type":"git","url":"https://github.com/example/project"},"name":"x"#;
        assert_eq!(
            parse_registry_repository(RegistryKind::Npm, npm).as_deref(),
            Some("https://github.com/example/project")
        );
    }

    #[test]
    fn reference_url_builders_validate_their_inputs() {
        assert_eq!(
            code_host_url(ResolverKind::GitHub, "dbowm91", "cargo-cleanme").as_deref(),
            Some("https://github.com/dbowm91/cargo-cleanme")
        );
        assert_eq!(
            code_host_url(ResolverKind::GitLab, "foo", "bar").as_deref(),
            Some("https://gitlab.com/foo/bar")
        );
        assert_eq!(
            code_host_url(ResolverKind::GitHub, "bad/name", "repo"),
            None
        );
        assert_eq!(code_host_url(ResolverKind::GitHub, "owner", ""), None);
        assert_eq!(code_host_url(ResolverKind::Gitea, "owner", "repo"), None);

        let wikipedia = wikipedia_url("Rust (programming language)").unwrap();
        assert!(wikipedia.starts_with("https://en.wikipedia.org/wiki/Rust"));
        assert!(!wikipedia.contains(' '));
        assert_eq!(wikipedia_url("   "), None);

        assert_eq!(
            arxiv_url("2101.00001").as_deref(),
            Some("https://arxiv.org/abs/2101.00001")
        );
        assert!(arxiv_url("hep-th/9901001").is_some());
        assert_eq!(arxiv_url("not-an-id"), None);
        assert_eq!(arxiv_url(""), None);

        assert_eq!(
            doi_url("10.1000/xyz123").as_deref(),
            Some("https://doi.org/10.1000/xyz123")
        );
        assert_eq!(doi_url("11.1000/xyz"), None);
        assert_eq!(doi_url("10.12/x"), None);
        assert_eq!(doi_url("10.1000/"), None);
    }

    #[test]
    fn resolver_evidence_ids_are_stable_and_prefixed() {
        let first = resolved_evidence(
            "https://github.com/foo/bar/",
            "foo/bar repository".into(),
            String::new(),
            "code_host",
            "primary_source",
        )
        .unwrap();
        let second = resolved_evidence(
            "https://github.com/foo/bar#readme",
            "foo/bar repository".into(),
            String::new(),
            "code_host",
            "primary_source",
        )
        .unwrap();
        assert_eq!(first.id, second.id);
        assert!(first.id.starts_with("rsv_"));
        assert_eq!(first.id.len(), 20);
        assert_eq!(first.metadata.authority, "high");
        assert_eq!(first.metadata.confidence, "high");
        assert_eq!(first.metadata.relevance, "strong");
        assert_eq!(
            url::Url::parse("https://github.com/foo/bar")
                .unwrap()
                .host_str(),
            Some("github.com")
        );
    }
}
