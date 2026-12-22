//! Discovery, launch and reaping of the owner-installed browser.
//!
//! The launch contract is fixed: a new headless (or headed) process, a random
//! debugging port read back from `DevToolsActivePort`, the dedicated profile
//! under the data directory, and a per-run cache directory that is removed at
//! teardown. No port is ever scanned and no default profile is ever touched.
//!
//! The process is owned by the session that started it, and the session is
//! owned by the run. Dropping either kills and reaps the child, so no browser
//! outlives its run.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use super::BrowserError;

/// One installed browser the module knows how to drive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BrowserBinary {
    pub(crate) name: &'static str,
    pub(crate) path: PathBuf,
}

/// The four supported families, in preference order. macOS bundles first, then
/// the usual PATH names, so a Homebrew Chromium or a Linux Edge works without
/// configuration.
const CANDIDATES: &[(&str, &[&str])] = &[
    (
        "Google Chrome",
        &[
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "google-chrome",
            "google-chrome-stable",
        ],
    ),
    (
        "Chromium",
        &[
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
            "chromium",
            "chromium-browser",
        ],
    ),
    (
        "Microsoft Edge",
        &[
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "microsoft-edge",
        ],
    ),
    (
        "Brave",
        &[
            "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
            "brave-browser",
        ],
    ),
];

/// Finds one installed browser. `EGGUI_BROWSER_BINARY` is an owner override for
/// a non-standard install; it is never set by EggUI and never points at a
/// bundled copy, because there is none.
pub(crate) fn installed() -> Option<BrowserBinary> {
    if let Ok(override_path) = std::env::var("EGGUI_BROWSER_BINARY") {
        let path = PathBuf::from(override_path);
        if path.is_file() {
            return Some(BrowserBinary {
                name: "Configured browser",
                path,
            });
        }
    }
    for (name, candidates) in CANDIDATES {
        for candidate in *candidates {
            let path = if candidate.starts_with('/') {
                PathBuf::from(candidate)
            } else {
                match find_in_path(candidate) {
                    Some(path) => path,
                    None => continue,
                }
            };
            if path.is_file() {
                return Some(BrowserBinary { name, path });
            }
        }
    }
    None
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|directory| directory.join(name))
        .find(|candidate| candidate.is_file())
}

/// The pid of the browser this profile's last EggUI process started. It is the
/// only handle a crash leaves behind, and it is what makes restart recovery
/// scoped: a pid is killed only when its command line names this profile.
const PID_FILE: &str = ".eggui-browser-pid";
/// A crash log cap; Chrome can be noisy and the file is never read in full.
const STDERR_LOG: &str = "chrome.log";

fn pid_path(profile: &Path) -> PathBuf {
    profile.join(PID_FILE)
}

/// Kills a browser a previous EggUI process started and never reaped. A hard
/// kill of the server (or a crash) skips `Drop`, so the child keeps the profile
/// locked and every later launch times out. Recovery is deliberately narrow: a
/// recorded pid, a matching command line, and only the dedicated profile.
pub(crate) async fn reap_stale(profile: &Path) {
    let path = pid_path(profile);
    let Ok(contents) = tokio::fs::read_to_string(&path).await else {
        return;
    };
    let Ok(pid) = contents.trim().parse::<u32>() else {
        let _ = tokio::fs::remove_file(&path).await;
        return;
    };
    if pid != std::process::id() {
        let command = std::process::Command::new("ps")
            .args(["-ww", "-p", &pid.to_string(), "-o", "command="])
            .output()
            .ok()
            .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
            .unwrap_or_default();
        if command_line_names_profile(&command, profile) {
            // SAFETY: a single pid from our own profile record, verified above.
            unsafe {
                libc::kill(pid as i32, libc::SIGKILL);
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    }
    let _ = tokio::fs::remove_file(&path).await;
}

/// True only when the flattened command line passes this exact profile as its
/// `--user-data-dir` value. A substring test would let `profile-a` kill a
/// `profile-a2` process after pid reuse.
fn command_line_names_profile(command: &str, profile: &Path) -> bool {
    const FLAG: &str = "--user-data-dir=";
    let profile = profile.display().to_string();
    command.match_indices(FLAG).any(|(index, _)| {
        let before = &command[..index];
        if before
            .chars()
            .next_back()
            .is_some_and(|character| !character.is_whitespace())
        {
            return false;
        }
        let rest = &command[index + FLAG.len()..];
        let (rest, quote) = match rest.strip_prefix('"') {
            Some(stripped) => (stripped, Some('"')),
            None => match rest.strip_prefix('\'') {
                Some(stripped) => (stripped, Some('\'')),
                None => (rest, None),
            },
        };
        let Some(after) = rest.strip_prefix(&profile) else {
            return false;
        };
        match quote {
            Some(quote) => after.starts_with(quote),
            None => after
                .chars()
                .next()
                .is_none_or(|character| character.is_whitespace()),
        }
    })
}

/// One running browser process and the facts needed to talk to it.
pub(crate) struct BrowserProcess {
    child: tokio::process::Child,
    profile: PathBuf,
    pub(crate) run_dir: PathBuf,
    pub(crate) port: u16,
    /// The browser-level websocket path from `DevToolsActivePort`.
    pub(crate) ws_path: String,
    reaped: bool,
}

impl BrowserProcess {
    pub(crate) fn ws_url(&self) -> String {
        format!("ws://127.0.0.1:{}{}", self.port, self.ws_path)
    }

    /// True while the child is alive. A crashed browser makes the next call
    /// `browser_unavailable`.
    #[cfg(test)]
    pub(crate) fn alive(&mut self) -> bool {
        !self.reaped && matches!(self.child.try_wait(), Ok(None))
    }

    /// Asks the browser to close, waits the grace period, then kills and
    /// reaps. Removing the run directory is part of the same step so a failure
    /// cannot leave both a process and its cache behind.
    pub(crate) async fn close(&mut self) {
        let _ = std::fs::remove_file(pid_path(&self.profile));
        if !self.reaped {
            // Polite close first: flushes the profile and releases the lock.
            let _ = tokio::time::timeout(
                Duration::from_millis(super::CLOSE_GRACE_MS),
                self.child.wait(),
            )
            .await;
            if matches!(self.child.try_wait(), Ok(None)) {
                let _ = self.child.start_kill();
                let _ = tokio::time::timeout(Duration::from_secs(2), self.child.wait()).await;
            }
            self.reaped = true;
        }
        self.remove_run_dir();
    }

    fn remove_run_dir(&self) {
        // The profile is durable and is never removed here; only this run's
        // cache and download staging directory are.
        let _ = std::fs::remove_dir_all(&self.run_dir);
    }
}

impl Drop for BrowserProcess {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(pid_path(&self.profile));
        if !self.reaped {
            let _ = self.child.start_kill();
            let _ = self.child.try_wait();
            self.reaped = true;
        }
        self.remove_run_dir();
    }
}

/// Starts one browser. The returned process is already answering on a
/// websocket; the caller only has to connect.
pub(crate) async fn launch(
    binary: &BrowserBinary,
    profile: &Path,
    run_dir: &Path,
    headed: bool,
) -> Result<BrowserProcess, BrowserError> {
    tokio::fs::create_dir_all(profile)
        .await
        .map_err(|_| BrowserError::Unavailable)?;
    restrict_permissions(profile).await;
    tokio::fs::create_dir_all(run_dir)
        .await
        .map_err(|_| BrowserError::Unavailable)?;
    // A browser a killed server left behind holds the profile; reap it first.
    reap_stale(profile).await;
    // A stale port file from a crashed launch would point at a dead port.
    let port_file = profile.join("DevToolsActivePort");
    let _ = tokio::fs::remove_file(&port_file).await;
    let log_path = run_dir.join(STDERR_LOG);
    let stderr = std::fs::File::create(&log_path)
        .map(Stdio::from)
        .unwrap_or_else(|_| Stdio::null());

    let cache = run_dir.join("cache");
    let mut command = tokio::process::Command::new(&binary.path);
    if !headed {
        command.arg("--headless=new");
    }
    command
        .arg("--remote-debugging-port=0")
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg("--no-first-run")
        .arg("--no-default-browser-check")
        .arg("--disable-extensions")
        .arg("--disable-component-update")
        .arg("--disable-sync")
        .arg(format!("--disk-cache-dir={}", cache.display()))
        .arg("about:blank")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(stderr)
        .kill_on_drop(true);
    let mut child = command.spawn().map_err(|_| BrowserError::Unavailable)?;

    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        if port_file.is_file()
            && let Ok(contents) = tokio::fs::read_to_string(&port_file).await
            && let Some((port, ws_path)) = parse_active_port(&contents)
        {
            if let Some(id) = child.id() {
                let _ = tokio::fs::write(pid_path(profile), id.to_string()).await;
            }
            return Ok(BrowserProcess {
                child,
                profile: profile.to_owned(),
                run_dir: run_dir.to_owned(),
                port,
                ws_path,
                reaped: false,
            });
        }
        if let Ok(Some(status)) = child.try_wait() {
            let log = std::fs::read_to_string(&log_path)
                .map(|log| {
                    log.chars()
                        .rev()
                        .take(2000)
                        .collect::<String>()
                        .chars()
                        .rev()
                        .collect::<String>()
                })
                .unwrap_or_default();
            tracing::warn!(
                browser = binary.name,
                %status,
                log = %log.replace('\n', " | "),
                "browser exited before a port was published"
            );
            let _ = std::fs::remove_dir_all(run_dir);
            return Err(BrowserError::Unavailable);
        }
        if tokio::time::Instant::now() >= deadline {
            let log = std::fs::read_to_string(&log_path)
                .map(|log| {
                    log.chars()
                        .rev()
                        .take(2000)
                        .collect::<String>()
                        .chars()
                        .rev()
                        .collect::<String>()
                })
                .unwrap_or_default();
            tracing::warn!(
                browser = binary.name,
                log = %log.replace('\n', " | "),
                "browser did not publish a debugging port in 20s"
            );
            let _ = child.start_kill();
            let _ = child.wait().await;
            let _ = std::fs::remove_dir_all(run_dir);
            return Err(BrowserError::Unavailable);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// `DevToolsActivePort` is two lines: the port and the browser websocket path.
/// The `/json/version` URL omits the port when the port is 0, so this file is
/// the only reliable source.
pub(crate) fn parse_active_port(contents: &str) -> Option<(u16, String)> {
    let mut lines = contents.lines();
    let port: u16 = lines.next()?.trim().parse().ok()?;
    let path = lines.next()?.trim();
    if port == 0 || !path.starts_with("/devtools/") {
        return None;
    }
    Some((port, path.to_owned()))
}

#[cfg(unix)]
async fn restrict_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(metadata) = tokio::fs::metadata(path).await {
        let mut permissions = metadata.permissions();
        permissions.set_mode(0o700);
        let _ = tokio::fs::set_permissions(path, permissions).await;
    }
}

#[cfg(not(unix))]
async fn restrict_permissions(_path: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_port_file_is_parsed_strictly() {
        assert_eq!(
            parse_active_port("51234\n/devtools/browser/abc-123\n"),
            Some((51234, "/devtools/browser/abc-123".to_owned()))
        );
        assert_eq!(parse_active_port(""), None);
        assert_eq!(parse_active_port("0\n/devtools/browser/x"), None);
        assert_eq!(parse_active_port("51234\n/json/version"), None);
        assert_eq!(parse_active_port("not-a-port\n/devtools/browser/x"), None);
    }

    #[test]
    fn stale_browser_matching_requires_the_exact_profile_argument() {
        let profile = Path::new("/tmp/eggui/profile-a");
        assert!(command_line_names_profile(
            "/Applications/Google Chrome --headless --user-data-dir=/tmp/eggui/profile-a --remote-debugging-port=0",
            profile
        ));
        assert!(command_line_names_profile(
            "chrome --user-data-dir=\"/tmp/eggui/profile-a\" --headless",
            profile
        ));
        assert!(!command_line_names_profile(
            "chrome --user-data-dir=/tmp/eggui/profile-a2 --headless",
            profile
        ));
        assert!(!command_line_names_profile(
            "chrome --other-user-data-dir=/tmp/eggui/profile-a",
            profile
        ));
        assert!(!command_line_names_profile(
            "chrome --profile-directory=/tmp/eggui/profile-a",
            profile
        ));
    }

    #[tokio::test]
    async fn the_installed_browser_is_discovered_or_absent() {
        // The discovery function must be total: it either names a real file or
        // reports that nothing is installed. It never invents a path.
        if let Some(binary) = installed() {
            assert!(binary.path.is_file());
            assert!(!binary.name.is_empty());
        }
    }

    #[tokio::test]
    async fn a_launched_browser_is_reaped_at_teardown() {
        let Some(binary) = installed() else {
            return;
        };
        let root =
            std::env::temp_dir().join(format!("eggui-browser-test-{}", uuid::Uuid::new_v4()));
        let profile = root.join("profile");
        let run_dir = root.join("run");
        let mut process = launch(&binary, &profile, &run_dir, false)
            .await
            .expect("launch");
        assert!(process.alive());
        assert!(process.port > 0);
        assert!(process.ws_path.starts_with("/devtools/"));
        assert!(run_dir.is_dir());
        let pid = process.child.id();
        process.close().await;
        assert!(!run_dir.exists(), "the run directory is removed");
        assert!(profile.is_dir(), "the durable profile is kept");
        // The port must stop answering: a dead process never accepts again.
        let address = std::net::SocketAddr::from(([127, 0, 0, 1], process.port));
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert!(
            tokio::net::TcpStream::connect(address).await.is_err(),
            "no browser process outlives its teardown (pid {pid:?})"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
