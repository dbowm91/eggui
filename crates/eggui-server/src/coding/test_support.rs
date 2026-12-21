//! Test-only fake `eggui-vm` runtime.
//!
//! The real helper needs macOS 26 on Apple silicon. CI is Linux, so the
//! supervisor and route tests install this shell-script helper into a runtime
//! directory and exercise the real spawn, readiness, stop and probe paths
//! without a VM. It is never compiled into a release binary.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::runtime_manager::CONTAINERIZATION_COMMIT;

/// How the fake guest process behaves after reporting readiness.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FakeBehavior {
    /// Stay alive until stdin closes (the normal long-lived VM).
    Hold,
    /// Exit with code 7 as soon as it is ready (a crashed helper).
    Crash,
    /// Never print the readiness marker (a boot timeout).
    NoReady,
    /// Fail every VM create the way Virtualization does while it releases a
    /// just-stopped VM's block devices.
    BootFail,
}

/// Install a fake runtime version and return the argument log path.
pub(crate) fn install_fake_runtime(runtime_root: &Path, behavior: FakeBehavior) -> PathBuf {
    let args_log = runtime_root.join("fake-args.log");
    let version = runtime_root.join("versions").join("0.1.0");
    std::fs::create_dir_all(&version).unwrap();
    std::fs::create_dir_all(runtime_root.join("images")).unwrap();

    let hold = match behavior {
        FakeBehavior::Hold => "cat > /dev/null\n",
        FakeBehavior::Crash => "exit 7\n",
        FakeBehavior::NoReady => "sleep 30\n",
        FakeBehavior::BootFail => "",
    };
    let ready = match behavior {
        FakeBehavior::NoReady | FakeBehavior::BootFail => "",
        _ => "printf 'eggui-vm: ready\\n' >&2\n",
    };
    // The transient create failure Virtualization reports while it releases a
    // just-stopped VM's block devices. Injected before the guest command so a
    // probe cannot reach its success branch.
    let boot = match behavior {
        FakeBehavior::BootFail => {
            "printf 'eggui-vm: runtime_boot_failed: cannot create VM: VZErrorDomain Code=2 \"The storage device attachment is invalid.\"\\n' >&2\n\
             exit 71\n"
        }
        _ => "",
    };
    let script = format!(
        "#!/bin/sh\n\
         if [ \"$1\" = \"probe\" ]; then\n\
           printf '%s\\n' '{{\"ok\":true,\"host_arch\":\"arm64\",\"os_version\":\"26.0\",\"virtualization_supported\":true,\"entitlement_present\":true,\"kernel_present\":true,\"initfs_present\":true,\"image_store_ok\":true,\"helper_version\":\"0.1.0\",\"containerization_commit\":\"{commit}\",\"errors\":[]}}'\n\
           exit 0\n\
         fi\n\
         if [ \"$1\" != \"run\" ]; then exit 9; fi\n\
         printf '%s\\n' \"$@\" > '{args}'\n\
         workspace=\"\"\n\
         command=\"\"\n\
         while [ $# -gt 0 ]; do\n\
           case \"$1\" in\n\
             --workspace) workspace=\"$2\"; shift 2 ;;\n\
             --seed-dir) shift 2 ;;\n\
             --) shift; command=\"$*\"; break ;;\n\
             *) shift ;;\n\
           esac\n\
         done\n\
         export FAKE_WORKSPACE=\"$workspace\"\n\
         {boot}\
         case \"$command\" in\n\
           *'.eggui-probe'*)\n\
             printf 'eggui-probe: ok\\n' > \"$workspace/.eggui-probe\"\n\
             cat \"$workspace/.eggui-probe\"\n\
             exit 0 ;;\n\
           *'sleep infinity'*)\n\
             {ready}{hold} ;;\n\
         esac\n\
         # Coding M003/M008: run the guest command with the helper's stdio so\n\
         # host-protocol frames and a fixture CodeGG binary flow exactly as in a\n\
         # real VM.\n\
         # Coding M009: the one-shot exec wrapper writes its capture files by\n\
         # absolute guest path. Map /workspace onto the fake helper's workspace\n\
         # so the fixture exercises the real wrapper contract without a VM.\n\
         if [ \"$1\" = \"/bin/sh\" ] && [ \"$2\" = \"-c\" ]; then\n\
           script=$(printf '%s' \"$3\" | sed \"s|/workspace|$workspace|g\")\n\
           shift 4\n\
           {ready}exec /bin/sh -c \"$script\" -- \"$@\"\n\
         fi\n\
         {ready}exec \"$@\"",
        commit = CONTAINERIZATION_COMMIT,
        args = args_log.display(),
        ready = ready,
        hold = hold,
        boot = boot,
    );
    let helper = version.join("eggui-vm");
    std::fs::write(&helper, &script).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    std::fs::write(version.join("kernel"), b"fake-kernel").unwrap();
    std::fs::write(
        version.join("initfs.json"),
        br#"{"reference":"fake.invalid/initfs:1","digest":"sha256:0000000000000000000000000000000000000000000000000000000000000000","version":"1","license":"Apache-2.0","source_url":"https://example.invalid"}"#,
    )
    .unwrap();
    let helper_sha256 = format!("{:x}", Sha256::digest(script.as_bytes()));
    let manifest = format!(
        "{{\"manifest\":{{\"format_version\":1,\"helper_version\":\"0.1.0\",\"containerization_commit\":\"{commit}\",\"kernel\":{{\"url\":\"https://example.invalid/kernel\",\"archive_sha256\":\"0\",\"member\":\"kernel\",\"sha256\":\"0\",\"size_bytes\":0,\"version\":\"fake\",\"license\":\"GPL-2.0-only\",\"source_url\":\"https://example.invalid\"}},\"initfs\":{{\"reference\":\"fake.invalid/initfs:1\",\"digest\":\"sha256:0\",\"version\":\"1\",\"license\":\"Apache-2.0\",\"source_url\":\"https://example.invalid\"}}}},\"installed_at_ms\":0,\"helper_sha256\":\"{helper_sha256}\",\"helper_signed\":false}}",
        commit = CONTAINERIZATION_COMMIT,
        helper_sha256 = helper_sha256,
    );
    std::fs::write(version.join("manifest.json"), manifest).unwrap();
    std::fs::write(runtime_root.join("current"), "0.1.0\n").unwrap();
    args_log
}

/// Prepare a data directory and install the fake runtime under
/// `<data_dir>/coding/runtime`, which is where `RuntimeManager::new` looks.
pub(crate) fn install_fake_runtime_for_data_dir(
    data_dir: &Path,
    behavior: FakeBehavior,
) -> PathBuf {
    install_fake_runtime(&data_dir.join("coding").join("runtime"), behavior)
}

/// A fake `codegg host --stdio` process. The scenario is its first argument;
/// the workspace it may write to is `FAKE_WORKSPACE`.
///
/// Only method names and scenario markers reach the log: a descriptor frame
/// carries the provider credential and must never be captured.
pub(crate) const FAKE_HOST: &str = r#"#!/bin/sh
SCENARIO=${1:-success}
LOG=${2:-/dev/null}
WS=${FAKE_WORKSPACE:-/tmp}
CAPS='["descriptor","streaming","cancellation","usage"]'
id_of() { printf '%s' "$1" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p'; }
turn_of() { printf '%s' "$1" | sed -n 's/.*"turnId":"\([^"]*\)".*/\1/p'; }
send() { printf '%s\n' "$1"; }
echo START >> "$LOG"
while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*)
      if [ "$SCENARIO" = "mismatch" ]; then
        send "{\"jsonrpc\":\"2.0\",\"id\":$(id_of "$line"),\"result\":{\"apiVersion\":2,\"codeggVersion\":\"9.9.9\",\"capabilities\":$CAPS}}"
      elif [ "$SCENARIO" = "nocap" ]; then
        send "{\"jsonrpc\":\"2.0\",\"id\":$(id_of "$line"),\"result\":{\"apiVersion\":1,\"capabilities\":[]}}"
      else
        send "{\"jsonrpc\":\"2.0\",\"id\":$(id_of "$line"),\"result\":{\"apiVersion\":1,\"codeggVersion\":\"0.1.0\",\"capabilities\":$CAPS}}"
      fi
      ;;
    *'"method":"session/open"'*)
      echo open >> "$LOG"
      send "{\"jsonrpc\":\"2.0\",\"id\":$(id_of "$line"),\"result\":{\"sessionId\":\"sess-1\",\"model\":\"fixture-model\",\"agent\":\"build\",\"workspace\":\"/workspace\"}}"
      ;;
    *'"method":"turn/submit"'*)
      prompt_id=$(id_of "$line")
      turn_id=$(turn_of "$line")
      echo prompt >> "$LOG"
      if [ "$SCENARIO" = "crash" ]; then exit 9; fi
      if [ "$SCENARIO" = "busy" ]; then
        send "{\"jsonrpc\":\"2.0\",\"id\":$prompt_id,\"error\":{\"code\":-32001,\"message\":\"a turn is already active\",\"data\":{\"class\":\"busy\",\"retryable\":true}}}"
        continue
      fi
      send "{\"jsonrpc\":\"2.0\",\"id\":$prompt_id,\"result\":{\"turnId\":\"$turn_id\"}}"
      if [ "$SCENARIO" = "cancel" ]; then
        while IFS= read -r cancel_line; do
          case "$cancel_line" in
            *'"method":"turn/cancel"'*)
              echo cancel >> "$LOG"
              send "{\"jsonrpc\":\"2.0\",\"id\":$(id_of "$cancel_line"),\"result\":{\"cancelled\":true}}"
              send "{\"jsonrpc\":\"2.0\",\"method\":\"turn/done\",\"params\":{\"sessionId\":\"sess-1\",\"turnId\":\"$turn_id\",\"stopReason\":\"cancelled\",\"usage\":{\"reported\":false}}}"
              break ;;
          esac
        done
        continue
      fi
      if [ "$SCENARIO" = "error" ]; then
        send "{\"jsonrpc\":\"2.0\",\"method\":\"turn/error\",\"params\":{\"sessionId\":\"sess-1\",\"turnId\":\"$turn_id\",\"class\":\"auth\",\"message\":\"upstream rejected the credential\",\"retryable\":false,\"providerStatus\":401,\"usage\":{\"reported\":false}}}"
        continue
      fi
      if [ "$SCENARIO" = "junk" ]; then
        send 'not json at all'
        continue
      fi
      send "{\"jsonrpc\":\"2.0\",\"method\":\"turn/text\",\"params\":{\"sessionId\":\"sess-1\",\"turnId\":\"$turn_id\",\"delta\":\"Built a pizza flappy bird page. \"}}"
      if [ "$SCENARIO" = "unknown" ]; then
        send "{\"jsonrpc\":\"2.0\",\"method\":\"turn/reasoning\",\"params\":{\"sessionId\":\"sess-1\",\"turnId\":\"$turn_id\",\"delta\":\"hidden\"}}"
      fi
      send "{\"jsonrpc\":\"2.0\",\"method\":\"turn/tool\",\"params\":{\"sessionId\":\"sess-1\",\"turnId\":\"$turn_id\",\"phase\":\"started\",\"toolId\":\"call_1\",\"toolName\":\"write\",\"arguments\":\"{\\\"path\\\":\\\"index.html\\\"}\"}}"
      if [ "$SCENARIO" = "fragmented" ]; then
        printf '%s' "{\"jsonrpc\":\"2.0\",\"method\":\"turn/text\",\"params\":{\"sessionId\":\"sess-1\",\"turnId\":\"$turn_id\",\"delta\":\"It lives "
        sleep 1
        printf '%s\n' 'in index.html."}}'
      else
        send "{\"jsonrpc\":\"2.0\",\"method\":\"turn/text\",\"params\":{\"sessionId\":\"sess-1\",\"turnId\":\"$turn_id\",\"delta\":\"It lives in index.html.\"}}"
      fi
      send "{\"jsonrpc\":\"2.0\",\"method\":\"turn/tool\",\"params\":{\"sessionId\":\"sess-1\",\"turnId\":\"$turn_id\",\"phase\":\"finished\",\"toolId\":\"call_1\",\"toolName\":\"write\",\"success\":true,\"output\":\"wrote 3 bytes\",\"truncated\":false}}"
      if [ "$SCENARIO" = "no-usage" ]; then
        send "{\"jsonrpc\":\"2.0\",\"method\":\"turn/usage\",\"params\":{\"sessionId\":\"sess-1\",\"turnId\":\"$turn_id\",\"reported\":false}}"
      else
        send "{\"jsonrpc\":\"2.0\",\"method\":\"turn/usage\",\"params\":{\"sessionId\":\"sess-1\",\"turnId\":\"$turn_id\",\"reported\":true,\"inputTokens\":812,\"outputTokens\":96,\"cachedTokens\":640}}"
      fi
      if [ ! -d "$WS/.git" ]; then
        git -C "$WS" init -q >/dev/null 2>&1 || true
        git -C "$WS" -c user.name=EggUI -c user.email=eggui@example.invalid \
          -c commit.gpgsign=false commit -q --allow-empty -m base >/dev/null 2>&1 || true
      fi
      mkdir -p "$WS/.eggui"
      printf '<html></html>\n' > "$WS/index.html"
      printf '{"version":1,"deliverables":[{"path":"index.html","title":"Pizza Flappy Bird","kind":"html","entrypoint":true}]}\n' > "$WS/.eggui/artifacts.json"
      if [ "$SCENARIO" = "no-usage" ]; then
        send "{\"jsonrpc\":\"2.0\",\"method\":\"turn/done\",\"params\":{\"sessionId\":\"sess-1\",\"turnId\":\"$turn_id\",\"stopReason\":\"end_turn\",\"usage\":{\"reported\":false}}}"
      elif [ "$SCENARIO" = "max-tokens" ]; then
        send "{\"jsonrpc\":\"2.0\",\"method\":\"turn/done\",\"params\":{\"sessionId\":\"sess-1\",\"turnId\":\"$turn_id\",\"stopReason\":\"max_tokens\",\"usage\":{\"reported\":true,\"inputTokens\":812,\"outputTokens\":96}}}"
      else
        send "{\"jsonrpc\":\"2.0\",\"method\":\"turn/done\",\"params\":{\"sessionId\":\"sess-1\",\"turnId\":\"$turn_id\",\"stopReason\":\"end_turn\",\"usage\":{\"reported\":true,\"inputTokens\":812,\"outputTokens\":96}}}"
      fi
      ;;
    *'"method":"turn/cancel"'*)
      echo cancel >> "$LOG"
      send "{\"jsonrpc\":\"2.0\",\"id\":$(id_of "$line"),\"result\":{\"cancelled\":false}}"
      ;;
    *'"method":"session/close"'*)
      echo close >> "$LOG"
      send "{\"jsonrpc\":\"2.0\",\"id\":$(id_of "$line"),\"result\":{\"closed\":true}}"
      ;;
    *) : ;;
  esac
done
"#;

/// Write the fake host script into `directory` and return its path.
pub(crate) fn write_fake_host(directory: &Path) -> PathBuf {
    let path = directory.join("fake-codegg-host.sh");
    std::fs::write(&path, FAKE_HOST).unwrap();
    path
}

// ---------------------------------------------------------------------------
// Live qualification helpers
// ---------------------------------------------------------------------------

/// The installed `eggui-vm` runtime a live (ignored) test drives.
///
/// `EGGUI_LIVE_RUNTIME_DIR` overrides the default installed location. The marker
/// check makes a missing install fail with a sentence instead of booting nothing.
pub(crate) fn live_runtime_root() -> PathBuf {
    let root = std::env::var_os("EGGUI_LIVE_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var("HOME").unwrap_or_default())
                .join(".local/share/eggui/coding/runtime")
        });
    assert!(
        root.join("current").is_file(),
        "no installed runtime at {}",
        root.display()
    );
    root
}

/// A host HTTP server the guest reaches through the VM's NAT address.
///
/// The server is a child `python3 -m http.server`: an in-process listener inside
/// the unsigned test binary is refused by the macOS application firewall, while
/// the system interpreter is already allowed to accept connections. `serve`
/// rewrites a served file so a test can change what the guest reads between runs.
pub(crate) struct LiveHostServer {
    child: std::process::Child,
    port: u16,
    directory: tempfile::TempDir,
}

impl LiveHostServer {
    /// The port the server listens on, for the guest's URL.
    pub(crate) fn port(&self) -> u16 {
        self.port
    }

    /// Replace the body of `name` in the served directory.
    pub(crate) fn serve(&self, name: &str, body: &str) {
        std::fs::write(self.directory.path().join(name), body).unwrap();
    }
}

impl Drop for LiveHostServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Serve a file named `marker` holding `body` on a free loopback port.
pub(crate) fn live_host_server(body: &str) -> LiveHostServer {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("marker"), body).unwrap();
    // Reserve a port, then hand it to the child; the gap is a local race only.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let child = std::process::Command::new("python3")
        .args([
            "-m",
            "http.server",
            &port.to_string(),
            "--bind",
            "0.0.0.0",
            "--directory",
            directory.path().to_str().unwrap(),
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("the host python3 serves the marker");
    for _ in 0..50 {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    LiveHostServer {
        child,
        port,
        directory,
    }
}
