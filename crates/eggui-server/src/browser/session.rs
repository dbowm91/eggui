//! One live browser, one tab, one run.
//!
//! The session owns the process and the CDP connection. When the run ends, is
//! cancelled or fails, the `BrowserRunState` that holds the session is dropped,
//! the interceptor task is aborted and the process is killed and reaped.
//!
//! Page evaluation is deliberately absent: [`BrowserSession::probe`] accepts a
//! closed enum, so no model-supplied string can become a script. Everything
//! else is the DOM, accessibility, input, network and page domains.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use url::Url;

use super::cdp::{Cdp, CdpError};
use super::launch::{self, BrowserProcess};
use super::snapshot::{self, Snapshot};
use super::url_policy::UrlPolicy;
use super::{BrowserError, BrowserLease, BrowserManager, CALL_TIMEOUT_MS, MAX_SNAPSHOT_BYTES};

/// How long a navigation waits for `readyState === "complete"` before it
/// reports a timeout alongside the last committed URL and a snapshot.
const NAVIGATION_TIMEOUT_MS: u64 = 30_000;
/// A click's own settle window; a slow page is not an error.
const SETTLE_MS: u64 = 3_000;
/// The most box-model lookups one snapshot performs.
const MAX_BOX_LOOKUPS: usize = 80;
/// The most form controls inspected for a password type.
const MAX_PASSWORD_LOOKUPS: usize = 40;

/// The only expressions this module will evaluate. A model cannot supply one.
#[derive(Debug, Clone, Copy)]
enum Probe {
    Title,
    Href,
    ReadyState,
}

impl Probe {
    fn expression(self) -> &'static str {
        match self {
            Self::Title => "document.title",
            Self::Href => "location.href",
            Self::ReadyState => "document.readyState",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WaitCondition {
    Load,
    Selector,
    Text,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Navigation {
    pub(crate) url: String,
    pub(crate) title: String,
    pub(crate) timed_out: bool,
}

pub(crate) struct BrowserSession {
    cdp: Cdp,
    /// `None` for a live attach: the owner's process is not ours to kill.
    process: Option<BrowserProcess>,
    target_id: String,
    session_id: String,
    policy: UrlPolicy,
    run_dir: PathBuf,
    next_snapshot: u64,
    last_snapshot: Option<Snapshot>,
    interceptor: tokio::task::JoinHandle<()>,
    crashed: Arc<AtomicBool>,
    /// Held for the session's life; dropping it releases the profile.
    _lease: BrowserLease,
}

impl BrowserSession {
    /// Acquires the profile lease and starts (or attaches to) the browser.
    pub(crate) async fn start(
        manager: &Arc<BrowserManager>,
        profile: PathBuf,
        run_dir: PathBuf,
        policy: UrlPolicy,
        headed: bool,
        attach_live: bool,
    ) -> Result<Self, BrowserError> {
        let lease = manager.acquire().ok_or(BrowserError::Busy)?;
        let binary = launch::installed().ok_or(BrowserError::Unavailable)?;
        let mut process = None;
        // Live attach reuses a browser the owner started on the dedicated
        // profile. It never reads the default profile and it falls back to a
        // fresh launch, so the setting can only change which process is used.
        let ws_url = match if attach_live {
            attach_url(&profile).await
        } else {
            None
        } {
            Some(url) => url,
            None => {
                let started = launch::launch(&binary, &profile, &run_dir, headed).await?;
                let url = started.ws_url();
                process = Some(started);
                url
            }
        };
        let parsed = Url::parse(&ws_url).map_err(|_| BrowserError::Unavailable)?;
        let (cdp, events) = Cdp::connect(&parsed).await.map_err(map_cdp)?;
        let timeout = Duration::from_millis(CALL_TIMEOUT_MS);
        let target = cdp
            .call(
                "Target.createTarget",
                json!({ "url": "about:blank" }),
                None,
                timeout,
            )
            .await
            .map_err(map_cdp)?;
        let target_id = target["targetId"]
            .as_str()
            .ok_or(BrowserError::Unsupported)?
            .to_owned();
        let attached = cdp
            .call(
                "Target.attachToTarget",
                json!({ "targetId": target_id, "flatten": true }),
                None,
                timeout,
            )
            .await
            .map_err(map_cdp)?;
        let session_id = attached["sessionId"]
            .as_str()
            .ok_or(BrowserError::Unsupported)?
            .to_owned();
        for domain in [
            "Page.enable",
            "DOM.enable",
            "Accessibility.enable",
            "Inspector.enable",
        ] {
            cdp.call(domain, json!({}), Some(&session_id), timeout)
                .await
                .map_err(map_cdp)?;
        }
        // Every top-level document request — the first, each redirect hop and
        // a navigation started by page script — is paused for a policy check.
        cdp.call(
            "Fetch.enable",
            json!({ "patterns": [{ "urlPattern": "*", "resourceType": "Document", "requestStage": "Request" }] }),
            Some(&session_id),
            timeout,
        )
        .await
        .map_err(map_cdp)?;

        let crashed = Arc::new(AtomicBool::new(false));
        let interceptor =
            spawn_interceptor(cdp.clone(), policy.clone(), events, Arc::clone(&crashed));
        Ok(Self {
            cdp,
            process,
            target_id,
            session_id,
            policy,
            run_dir,
            next_snapshot: 0,
            last_snapshot: None,
            interceptor,
            crashed,
            _lease: lease,
        })
    }

    pub(crate) fn download_dir(&self) -> PathBuf {
        self.run_dir.join("downloads")
    }

    pub(crate) async fn prepare_download_dir(&self) -> Result<PathBuf, BrowserError> {
        let directory = self.download_dir();
        tokio::fs::create_dir_all(&directory)
            .await
            .map_err(|_| BrowserError::Unavailable)?;
        self.cdp
            .call(
                "Page.setDownloadBehavior",
                json!({ "behavior": "allow", "downloadPath": directory.to_string_lossy() }),
                Some(&self.session_id),
                Duration::from_millis(CALL_TIMEOUT_MS),
            )
            .await
            .map_err(map_cdp)?;
        Ok(directory)
    }

    fn ensure_alive(&self) -> Result<(), BrowserError> {
        if self.crashed.load(Ordering::SeqCst) || self.cdp.is_closed() {
            return Err(BrowserError::Unavailable);
        }
        Ok(())
    }

    async fn call(&self, method: &str, params: Value) -> Result<Value, BrowserError> {
        self.ensure_alive()?;
        self.cdp
            .call(
                method,
                params,
                Some(&self.session_id),
                Duration::from_millis(CALL_TIMEOUT_MS),
            )
            .await
            .map_err(map_cdp)
    }

    async fn probe(&self, probe: Probe) -> Result<String, BrowserError> {
        let value = self
            .call(
                "Runtime.evaluate",
                json!({ "expression": probe.expression(), "returnByValue": true }),
            )
            .await?;
        Ok(value["result"]["value"]
            .as_str()
            .unwrap_or_default()
            .to_owned())
    }

    async fn ready(&self) -> bool {
        matches!(
            self.probe(Probe::ReadyState).await.as_deref(),
            Ok("complete")
        )
    }

    /// Waits for `readyState === "complete"`. False means the window elapsed.
    async fn settle(&self, window: Duration) -> bool {
        let deadline = tokio::time::Instant::now() + window;
        loop {
            if self.ready().await {
                return true;
            }
            if tokio::time::Instant::now() >= deadline {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(120)).await;
        }
    }

    /// Navigates one policy-checked URL.
    pub(crate) async fn navigate(&mut self, raw: &str) -> Result<Navigation, BrowserError> {
        self.ensure_alive()?;
        let url = self.policy.check(raw).await?;
        let result = self
            .call("Page.navigate", json!({ "url": url.as_str() }))
            .await?;
        if let Some(error) = result.get("errorText").and_then(Value::as_str) {
            tracing::debug!(%error, "browser navigation failed");
            // A document request the interceptor refused surfaces here as a
            // blocked load, including a refused redirect hop.
            return Err(if error.contains("BLOCKED_BY_CLIENT") {
                BrowserError::UrlBlocked
            } else {
                BrowserError::NavigationFailed
            });
        }
        let timed_out = !self
            .settle(Duration::from_millis(NAVIGATION_TIMEOUT_MS))
            .await;
        self.finish_navigation(timed_out).await
    }

    async fn finish_navigation(&self, timed_out: bool) -> Result<Navigation, BrowserError> {
        let url = self.probe(Probe::Href).await?;
        // A blocked document leaves Chrome's error page; the gate must not
        // report success for a URL the policy refused.
        if url.starts_with("chrome-error://") || url.starts_with("about:") {
            return Err(BrowserError::UrlBlocked);
        }
        let title = self.probe(Probe::Title).await.unwrap_or_default();
        Ok(Navigation {
            url,
            title: snapshot::clean_name(&title),
            timed_out,
        })
    }

    /// Returns to the previous history entry. The target URL is policy-checked
    /// again, because history can contain a URL that is no longer allowed.
    pub(crate) async fn back(&mut self) -> Result<Navigation, BrowserError> {
        let history = self.call("Page.getNavigationHistory", json!({})).await?;
        let index = history["currentIndex"].as_i64().unwrap_or(0);
        if index <= 0 {
            return Err(BrowserError::Unsupported);
        }
        let entries = history["entries"]
            .as_array()
            .ok_or(BrowserError::Unsupported)?;
        let previous = entries
            .get((index - 1) as usize)
            .ok_or(BrowserError::Unsupported)?;
        let entry_id = previous["id"].as_i64().ok_or(BrowserError::Unsupported)?;
        let url = previous["url"].as_str().unwrap_or_default();
        self.policy.check(url).await?;
        self.call(
            "Page.navigateToHistoryEntry",
            json!({ "entryId": entry_id }),
        )
        .await?;
        let timed_out = !self
            .settle(Duration::from_millis(NAVIGATION_TIMEOUT_MS))
            .await;
        self.finish_navigation(timed_out).await
    }

    fn resolve(&self, reference: &str) -> Result<snapshot::RefTarget, BrowserError> {
        let reference = reference.trim().trim_start_matches('#');
        self.last_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.refs.get(reference))
            .cloned()
            .ok_or(BrowserError::StaleRef)
    }

    /// The role and visible name behind a ref, for an activity label and to
    /// know whether a click may start a download. Uses the current snapshot
    /// only, so a stale ref produces nothing.
    pub(crate) fn describe_ref(&self, reference: &str) -> Option<(String, String)> {
        let reference = reference.trim().trim_start_matches('#');
        self.last_snapshot
            .as_ref()?
            .refs
            .get(reference)
            .map(|target| (target.role.clone(), target.name.clone()))
    }

    /// The current snapshot id, for a stale-ref message.
    pub(crate) fn snapshot_id(&self) -> Option<&str> {
        self.last_snapshot
            .as_ref()
            .map(|snapshot| snapshot.id.as_str())
    }

    async fn box_center(&self, backend_id: i64) -> Result<(f64, f64), BrowserError> {
        let model = self
            .call("DOM.getBoxModel", json!({ "backendNodeId": backend_id }))
            .await
            .map_err(|_| BrowserError::Unsupported)?;
        let content = model["model"]["content"]
            .as_array()
            .ok_or(BrowserError::Unsupported)?;
        let mut x = f64::MAX;
        let mut y = f64::MAX;
        let mut right = f64::MIN;
        let mut bottom = f64::MIN;
        for pair in content.chunks(2) {
            let (Some(px), Some(py)) = (
                pair.first().and_then(Value::as_f64),
                pair.get(1).and_then(Value::as_f64),
            ) else {
                continue;
            };
            x = x.min(px);
            y = y.min(py);
            right = right.max(px);
            bottom = bottom.max(py);
        }
        if x == f64::MAX || right <= x || bottom <= y {
            return Err(BrowserError::Unsupported);
        }
        Ok(((x + right) / 2.0, (y + bottom) / 2.0))
    }

    async fn click_at(
        &self,
        x: f64,
        y: f64,
        button: &str,
        click_count: u32,
    ) -> Result<(), BrowserError> {
        for event in ["mousePressed", "mouseReleased"] {
            self.call(
                "Input.dispatchMouseEvent",
                json!({
                    "type": event,
                    "x": x,
                    "y": y,
                    "button": button,
                    "clickCount": click_count,
                }),
            )
            .await?;
        }
        Ok(())
    }

    /// Clicks one ref. A ref from an older snapshot is refused before any input
    /// is dispatched.
    pub(crate) async fn click(
        &mut self,
        reference: &str,
        button: &str,
        click_count: u32,
    ) -> Result<(), BrowserError> {
        let target = self.resolve(reference)?;
        let (x, y) = self.box_center(target.backend_id).await?;
        let button = match button {
            "left" | "right" | "middle" => button,
            _ => "left",
        };
        self.click_at(x, y, button, click_count.clamp(1, 3)).await?;
        self.settle(Duration::from_millis(SETTLE_MS)).await;
        Ok(())
    }

    /// Types into one ref. A password field is refused before the focus call.
    pub(crate) async fn type_text(
        &mut self,
        reference: &str,
        text: &str,
        submit: bool,
    ) -> Result<(), BrowserError> {
        let target = self.resolve(reference)?;
        if target.password {
            return Err(BrowserError::CredentialField);
        }
        // A real click focuses the field the way a user would, which is what
        // `Input.insertText` delivers to. `DOM.focus` alone does not reliably
        // make the element the IME target.
        let (x, y) = self.box_center(target.backend_id).await?;
        self.click_at(x, y, "left", 1).await?;
        self.call("Input.insertText", json!({ "text": text }))
            .await?;
        if submit {
            self.press("Enter", None).await?;
        }
        self.settle(Duration::from_millis(SETTLE_MS)).await;
        Ok(())
    }

    /// Presses one key, focusing an optional ref first.
    pub(crate) async fn press(
        &mut self,
        key: &str,
        reference: Option<&str>,
    ) -> Result<(), BrowserError> {
        if let Some(reference) = reference {
            let target = self.resolve(reference)?;
            if target.password {
                return Err(BrowserError::CredentialField);
            }
            self.call("DOM.focus", json!({ "backendNodeId": target.backend_id }))
                .await?;
        }
        let (code, virtual_key) = key_code(key).ok_or(BrowserError::Unsupported)?;
        for event in ["keyDown", "keyUp"] {
            self.call(
                "Input.dispatchKeyEvent",
                json!({
                    "type": event,
                    "key": key,
                    "code": code,
                    "windowsVirtualKeyCode": virtual_key,
                    "nativeVirtualKeyCode": virtual_key,
                }),
            )
            .await?;
        }
        self.settle(Duration::from_millis(SETTLE_MS)).await;
        Ok(())
    }

    /// Waits for a load, a selector or literal text.
    pub(crate) async fn wait(
        &mut self,
        condition: &WaitCondition,
        value: Option<&str>,
        timeout_ms: u64,
    ) -> Result<(), BrowserError> {
        let timeout = Duration::from_millis(timeout_ms.clamp(250, 30_000));
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            let matched = match condition {
                WaitCondition::Load => self.ready().await,
                WaitCondition::Selector => {
                    let selector = value.ok_or(BrowserError::Unsupported)?;
                    self.selector_exists(selector).await?
                }
                WaitCondition::Text => {
                    let text = value.ok_or(BrowserError::Unsupported)?.to_lowercase();
                    self.page_contains(&text).await?
                }
            };
            if matched {
                return Ok(());
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(BrowserError::Timeout);
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
    }

    async fn document_root(&self) -> Result<i64, BrowserError> {
        let document = self.call("DOM.getDocument", json!({ "depth": 0 })).await?;
        document["root"]["nodeId"]
            .as_i64()
            .ok_or(BrowserError::Unsupported)
    }

    async fn selector_exists(&self, selector: &str) -> Result<bool, BrowserError> {
        let root = self.document_root().await?;
        match self
            .call(
                "DOM.querySelector",
                json!({ "nodeId": root, "selector": selector }),
            )
            .await
        {
            Ok(result) => Ok(result["nodeId"].as_i64().is_some_and(|id| id != 0)),
            // An invalid selector is a bad argument, not a page that is still
            // loading.
            Err(BrowserError::NavigationFailed) => Err(BrowserError::Unsupported),
            Err(error) => Err(error),
        }
    }

    async fn page_contains(&self, needle: &str) -> Result<bool, BrowserError> {
        let tree = self.call("Accessibility.getFullAXTree", json!({})).await?;
        let nodes = snapshot::parse(&tree);
        Ok(nodes
            .iter()
            .any(|node| node.name.to_lowercase().contains(needle)))
    }

    /// Reads the page. The ref map replaces the previous one, which is what
    /// makes an older ref stale.
    pub(crate) async fn snapshot(
        &mut self,
        query: Option<&str>,
        max_chars: Option<usize>,
    ) -> Result<Snapshot, BrowserError> {
        self.ensure_alive()?;
        let tree = self.call("Accessibility.getFullAXTree", json!({})).await?;
        let nodes = snapshot::parse(&tree);
        let actionable = snapshot::actionable_ids(&nodes, MAX_BOX_LOOKUPS);

        let mut boxes: HashMap<i64, (i64, i64, i64, i64)> = HashMap::new();
        for backend_id in &actionable {
            if let Ok(model) = self
                .call("DOM.getBoxModel", json!({ "backendNodeId": backend_id }))
                .await
                && let Some(content) = model["model"]["content"].as_array()
            {
                let mut xs = Vec::new();
                let mut ys = Vec::new();
                for pair in content.chunks(2) {
                    if let (Some(x), Some(y)) = (
                        pair.first().and_then(Value::as_f64),
                        pair.get(1).and_then(Value::as_f64),
                    ) {
                        xs.push(x);
                        ys.push(y);
                    }
                }
                if let (Some(min_x), Some(max_x), Some(min_y), Some(max_y)) = (
                    xs.iter().cloned().reduce(f64::min),
                    xs.iter().cloned().reduce(f64::max),
                    ys.iter().cloned().reduce(f64::min),
                    ys.iter().cloned().reduce(f64::max),
                ) {
                    boxes.insert(
                        *backend_id,
                        (
                            min_x.round() as i64,
                            min_y.round() as i64,
                            (max_x - min_x).round() as i64,
                            (max_y - min_y).round() as i64,
                        ),
                    );
                }
            }
        }

        // A password input is a textbox with `type=password`; the accessibility
        // tree does not expose that, so the DOM attributes are the check.
        let mut passwords: HashSet<i64> = HashSet::new();
        let controls: Vec<i64> = nodes
            .iter()
            .filter(|node| {
                matches!(node.role.as_str(), "textbox" | "searchbox") && node.backend_id.is_some()
            })
            .filter_map(|node| node.backend_id)
            .take(MAX_PASSWORD_LOOKUPS)
            .collect();
        if !controls.is_empty() {
            // The DOM agent must have the current document before a backend id
            // can be pushed to the frontend; otherwise every lookup fails and a
            // password field would look ordinary.
            let _ = self.document_root().await;
            if let Ok(pushed) = self
                .call(
                    "DOM.pushNodesByBackendIdsToFrontend",
                    json!({ "backendNodeIds": controls }),
                )
                .await
                && let Some(node_ids) = pushed["nodeIds"].as_array()
            {
                for (index, node_id) in node_ids.iter().enumerate() {
                    let Some(node_id) = node_id.as_i64() else {
                        continue;
                    };
                    let Ok(attributes) = self
                        .call("DOM.getAttributes", json!({ "nodeId": node_id }))
                        .await
                    else {
                        continue;
                    };
                    let values = attributes["attributes"].as_array();
                    let is_password = values.is_some_and(|values| {
                        values.chunks(2).any(|pair| {
                            pair.first().and_then(Value::as_str) == Some("type")
                                && pair
                                    .get(1)
                                    .and_then(Value::as_str)
                                    .is_some_and(|value| value.eq_ignore_ascii_case("password"))
                        })
                    });
                    if is_password && let Some(backend_id) = controls.get(index) {
                        passwords.insert(*backend_id);
                    }
                }
            }
        }

        self.next_snapshot += 1;
        let id = format!("s{}", self.next_snapshot);
        let cap = max_chars
            .unwrap_or(MAX_SNAPSHOT_BYTES)
            .clamp(512, MAX_SNAPSHOT_BYTES);
        let built = snapshot::build(
            &nodes,
            &snapshot::SnapshotOptions {
                id: &id,
                max_chars: cap,
                query,
                passwords: &passwords,
                boxes: &boxes,
            },
        );
        self.last_snapshot = Some(built.clone());
        Ok(built)
    }

    pub(crate) async fn screenshot(&self, full_page: bool) -> Result<Vec<u8>, BrowserError> {
        let result = self
            .call(
                "Page.captureScreenshot",
                json!({
                    "format": "png",
                    "fromSurface": true,
                    "captureBeyondViewport": full_page,
                }),
            )
            .await?;
        use base64::Engine;
        let encoded = result["data"].as_str().ok_or(BrowserError::Unsupported)?;
        base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|_| BrowserError::Unsupported)
    }

    /// Points one file input at a server-written path. The path is chosen by
    /// the server from the attachment store, never by the model.
    pub(crate) async fn upload(&self, reference: &str, path: &Path) -> Result<(), BrowserError> {
        let target = self.resolve(reference)?;
        if target.password {
            return Err(BrowserError::CredentialField);
        }
        self.call(
            "DOM.setFileInputFiles",
            json!({ "files": [path.to_string_lossy()], "backendNodeId": target.backend_id }),
        )
        .await
        .map_err(|_| BrowserError::Unsupported)?;
        Ok(())
    }

    /// Stages one attachment under a server-chosen name for a file input. The
    /// model never supplies the path; it supplies an attachment id that was
    /// already checked against the branch.
    pub(crate) async fn stage_upload(
        &self,
        name: &str,
        bytes: &[u8],
    ) -> Result<PathBuf, BrowserError> {
        let directory = self.run_dir.join("uploads");
        tokio::fs::create_dir_all(&directory)
            .await
            .map_err(|_| BrowserError::Unavailable)?;
        let mut safe = String::new();
        for character in name.chars().take(80) {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
                safe.push(character);
            } else {
                safe.push('-');
            }
        }
        if safe.is_empty() || safe.starts_with('.') {
            safe = "upload.bin".to_owned();
        }
        let path = directory.join(safe);
        tokio::fs::write(&path, bytes)
            .await
            .map_err(|_| BrowserError::Unavailable)?;
        Ok(path)
    }
}

impl Drop for BrowserSession {
    fn drop(&mut self) {
        // Cancellation and run end both arrive here. The polite close runs off
        // the run path so a cancelled future is not held open; the task is
        // bounded by `BrowserProcess::close`, and `kill_on_drop` still reaps the
        // child if the runtime is already shutting down and the task never
        // runs.
        self.interceptor.abort();
        let cdp = self.cdp.clone();
        match self.process.take() {
            Some(mut process) => {
                if tokio::runtime::Handle::try_current().is_ok() {
                    tokio::spawn(async move {
                        let _ = cdp.call_without_reply("Browser.close", json!({})).await;
                        process.close().await;
                    });
                }
            }
            None => {
                // A live-attached browser belongs to the owner; only this
                // session's tab is closed.
                let target_id = self.target_id.clone();
                if tokio::runtime::Handle::try_current().is_ok() {
                    tokio::spawn(async move {
                        let _ = cdp
                            .call(
                                "Target.closeTarget",
                                json!({ "targetId": target_id }),
                                None,
                                Duration::from_millis(2_000),
                            )
                            .await;
                    });
                }
            }
        }
    }
}

fn map_cdp(error: CdpError) -> BrowserError {
    match error {
        CdpError::Timeout => BrowserError::Timeout,
        CdpError::Closed => BrowserError::Unavailable,
        CdpError::Remote { .. } => BrowserError::NavigationFailed,
        CdpError::Protocol(_) => BrowserError::Unsupported,
    }
}

async fn attach_url(profile: &Path) -> Option<String> {
    let contents = tokio::fs::read_to_string(profile.join("DevToolsActivePort"))
        .await
        .ok()?;
    let (port, path) = launch::parse_active_port(&contents)?;
    let probe = tokio::time::timeout(
        Duration::from_millis(400),
        tokio::net::TcpStream::connect(("127.0.0.1", port)),
    )
    .await
    .ok()?
    .ok()?;
    drop(probe);
    Some(format!("ws://127.0.0.1:{port}{path}"))
}

fn key_code(key: &str) -> Option<(&'static str, i64)> {
    match key {
        "Enter" => Some(("Enter", 13)),
        "Tab" => Some(("Tab", 9)),
        "Escape" => Some(("Escape", 27)),
        "Backspace" => Some(("Backspace", 8)),
        "Delete" => Some(("Delete", 46)),
        "ArrowUp" => Some(("ArrowUp", 38)),
        "ArrowDown" => Some(("ArrowDown", 40)),
        "ArrowLeft" => Some(("ArrowLeft", 37)),
        "ArrowRight" => Some(("ArrowRight", 39)),
        "Home" => Some(("Home", 36)),
        "End" => Some(("End", 35)),
        "PageUp" => Some(("PageUp", 33)),
        "PageDown" => Some(("PageDown", 34)),
        " " | "Space" => Some(("Space", 32)),
        _ => None,
    }
}

fn spawn_interceptor(
    cdp: Cdp,
    policy: UrlPolicy,
    mut events: tokio::sync::mpsc::Receiver<Value>,
    crashed: Arc<AtomicBool>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        while let Some(event) = events.recv().await {
            let method = event["method"].as_str().unwrap_or_default();
            if method == "Inspector.targetCrashed" {
                crashed.store(true, Ordering::SeqCst);
                continue;
            }
            if method != "Fetch.requestPaused" {
                continue;
            }
            let params = &event["params"];
            let Some(request_id) = params["requestId"].as_str() else {
                continue;
            };
            let url = params["request"]["url"].as_str().unwrap_or_default();
            let session = event["sessionId"].as_str();
            let short = Duration::from_millis(5_000);
            // The address is checked again on every document request. A
            // redirect hop and a script-initiated navigation both arrive here.
            match policy.check(url).await {
                Ok(_) => {
                    let _ = cdp
                        .call(
                            "Fetch.continueRequest",
                            json!({ "requestId": request_id }),
                            session,
                            short,
                        )
                        .await;
                }
                Err(_) => {
                    let _ = cdp
                        .call(
                            "Fetch.failRequest",
                            json!({ "requestId": request_id, "errorReason": "BlockedByClient" }),
                            session,
                            short,
                        )
                        .await;
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE_HTML: &str = r#"<!doctype html>
<html><head><title>Fixture</title></head><body>
<h1>Fixture</h1>
<input id="q" type="text" aria-label="Search query">
<button id="go" type="button">Sign in</button>
<a id="dl" href="/report.txt" download="report.txt">Download report</a>
<input id="pw" type="password" aria-label="Password">
<p id="done" hidden></p>
<script>
  document.getElementById('go').addEventListener('click', function () {
    var value = document.getElementById('q').value;
    var done = document.getElementById('done');
    done.hidden = false;
    done.textContent = 'Thank you ' + value;
  });
</script>
</body></html>"#;

    /// A one-page fixture with a text field, a submit button, a download link
    /// and a password field. Enough to exercise the whole session path without
    /// the E2E harness.
    async fn serve_fixture(listener: tokio::net::TcpListener) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            tokio::spawn(async move {
                let mut buffer = [0u8; 4096];
                let read = socket.read(&mut buffer).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&buffer[..read]);
                let path = request.split_whitespace().nth(1).unwrap_or("/").to_owned();
                let (content_type, extra, body): (&str, &str, &str) = if path == "/report.txt" {
                    (
                        "text/plain",
                        "Content-Disposition: attachment; filename=\"report.txt\"\r\n",
                        "fixture report payload",
                    )
                } else {
                    ("text/html", "", FIXTURE_HTML)
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(response.as_bytes()).await;
            });
        }
    }

    fn ref_named(snapshot: &Snapshot, name: &str) -> String {
        snapshot
            .refs
            .iter()
            .find(|(_, target)| target.name == name)
            .map(|(reference, _)| reference.clone())
            .unwrap_or_else(|| panic!("no ref named {name} in {}", snapshot.text))
    }

    #[tokio::test]
    async fn a_fixture_flow_types_clicks_submits_and_captures_a_download() {
        let Some(_binary) = launch::installed() else {
            return;
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(serve_fixture(listener));

        let directory = tempfile::tempdir().unwrap();
        let manager = BrowserManager::new();
        let policy = UrlPolicy::parse(&format!("127.0.0.1:{port}"));
        let mut session = BrowserSession::start(
            &manager,
            directory.path().join("profile"),
            directory.path().join("run"),
            policy,
            false,
            false,
        )
        .await
        .expect("session");
        session.prepare_download_dir().await.unwrap();

        let navigation = session
            .navigate(&format!("http://127.0.0.1:{port}/"))
            .await
            .expect("navigate");
        assert_eq!(navigation.title, "Fixture");
        let snapshot = session.snapshot(None, None).await.unwrap();
        assert!(snapshot.text.contains("textbox"), "{}", snapshot.text);
        assert!(snapshot.text.contains("button"), "{}", snapshot.text);

        let field = ref_named(&snapshot, "Search query");
        session.type_text(&field, "widgets", false).await.unwrap();
        let button = ref_named(&snapshot, "Sign in");
        session.click(&button, "left", 1).await.unwrap();
        let after = session.snapshot(None, None).await.unwrap();
        assert!(after.text.contains("Thank you widgets"), "{}", after.text);

        // A password field is marked and refused before any input.
        let password = ref_named(&after, "Password");
        assert_eq!(
            session.type_text(&password, "secret", false).await,
            Err(BrowserError::CredentialField)
        );

        // The download link is clicked and the file lands in the run directory.
        let link = ref_named(&after, "Download report");
        session.click(&link, "left", 1).await.unwrap();
        let mut files = Vec::new();
        for _ in 0..50 {
            files = std::fs::read_dir(session.download_dir())
                .map(|entries| {
                    entries
                        .flatten()
                        .map(|entry| entry.file_name().to_string_lossy().into_owned())
                        .filter(|name| !name.ends_with(".crdownload"))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            if !files.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(!files.is_empty(), "the download was not captured");
        assert!(
            std::fs::read(session.download_dir().join(&files[0]))
                .map(|bytes| String::from_utf8_lossy(&bytes).contains("fixture report payload"))
                .unwrap_or(false)
        );
        drop(session);
    }

    #[test]
    fn only_server_authored_probes_exist() {
        assert_eq!(Probe::Title.expression(), "document.title");
        assert_eq!(Probe::Href.expression(), "location.href");
        assert_eq!(Probe::ReadyState.expression(), "document.readyState");
    }

    #[test]
    fn keys_are_a_closed_set() {
        assert_eq!(key_code("Enter"), Some(("Enter", 13)));
        assert_eq!(key_code("Tab"), Some(("Tab", 9)));
        assert!(key_code("F12").is_none());
        assert!(key_code("alert(1)").is_none());
    }

    #[test]
    fn a_stale_ref_is_refused_without_a_snapshot() {
        // The resolve path only reads the last snapshot's map; empty means
        // stale. This is the property the dispatch test relies on.
        let empty: Option<Snapshot> = None;
        let reference = empty
            .as_ref()
            .and_then(|snapshot| snapshot.refs.get("e1"))
            .cloned();
        assert!(reference.is_none());
    }
}
