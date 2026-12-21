//! Coding: the local VM runtime and its workspaces.
//!
//! M001 owns [`RuntimeManager`], the versioned `eggui-vm` helper, the kernel
//! and initfs pins, the `probe` and the only helper spawn. M002 builds the
//! workspace store, allocation, path guard and [`WorkspaceSupervisor`] on top
//! and never starts a VM any other way.
//!
//! There is no Apple `container` dependency here: no CLI, no daemon, no
//! launchd label, no XPC service and no administrator install. The helper is an
//! ordinary child process that boots one Linux VM per workspace and stops when
//! its stdin closes.

// `RuntimeManager::run` and `RunningHelper` are the frozen M001 contract the
// workspace supervisor (M002) and the host client (M003/M008) call. Some
// supervisor entry points (clean artifacts, reconciliation helpers) also land
// before their first caller, so the module is not dead code.
#![allow(dead_code)]

mod artifacts;
pub(crate) mod check_runner;
pub(crate) mod maintenance;
mod routes;
mod runtime_manager;
mod supervisor;
#[cfg(test)]
pub(crate) mod test_support;
pub(crate) mod tools;
mod workspace;
mod workspace_routes;

pub mod host;

#[allow(unused_imports)]
pub use routes::{
    RollbackRequest, coding_runtime_rollback, coding_runtime_setup, coding_runtime_status,
    coding_runtime_versions, create_coding_artifact_preview, remove_coding_artifact,
};
// The full set is the M001 contract; M002 and M003 import it from here.
#[allow(unused_imports)]
pub use runtime_manager::{
    CONTAINERIZATION_COMMIT, InitfsPin, KernelPin, NetworkMode, ProbeReport, READY_MARKER, RunSpec,
    RunningHelper, RuntimeError, RuntimeIssue, RuntimeManager, RuntimeManifest, RuntimeStatus,
    SetupState,
};
#[allow(unused_imports)]
pub use supervisor::{
    CodingLaunch, CodingPipes, CodingWorkspaceView, WorkspaceActivity, WorkspaceDeleteFailure,
    WorkspaceDeleteReport, WorkspaceError, WorkspaceListingView, WorkspaceProbeResult,
    WorkspaceSupervisor,
};
#[allow(unused_imports)]
pub use workspace::WorkspaceLayout;
#[allow(unused_imports)]
pub use workspace_routes::{
    CreateWorkspaceRequest, DeleteWorkspaceFilesRequest, coding_workspace_storage,
    create_coding_workspace, delete_coding_workspace, delete_coding_workspace_files,
    get_coding_workspace, list_coding_workspace_files, list_coding_workspaces,
    measure_coding_workspace, probe_coding_workspace, start_coding_workspace,
    stop_coding_workspace,
};

pub(crate) use maintenance::{spawn as spawn_maintenance, startup as startup_workspaces};

#[allow(unused_imports)]
pub use artifacts::{
    ArtifactKind, CaptureOutcome, Deliverable, MAX_PREVIEW_BYTES, ManifestValidation,
    PreviewDenied, PreviewGrantView, PreviewLookup, PreviewRegistry, artifact_event,
    artifact_note_line, artifact_part, capture_for_run, frame_origins, preview_csp,
    preview_media_type, validate_manifest, validate_relative_path,
};
#[allow(unused_imports)]
pub use host::{
    CodingDelegate, CodingError, CodingNetwork, CodingProgress, CodingTurnOutcome,
    CodingTurnRequest, CodingTurnStatus, HostReply, HostSession, HostTransportError,
    MAX_ACTIVITY_ROWS, ModelMetadata, PROGRESS_CHANNEL_CAPACITY, ProgressSink, ProviderDescriptor,
    Secret, TurnUsage, build_brief, coding_deadline, coding_note, coding_result_part,
    discovery_metadata, format_result, last_relevant_instruction, map_failure_class, network_env,
    provider_descriptor, resolve_coding_agent, resolve_coding_model, resolve_provider_key,
    sanitize_label, validate_proxy_url,
};
#[allow(unused_imports)]
pub use workspace::{StagedInput, stage_inputs};

/// The pinned coding image (Coding 006), and the only place its identity lives.
///
/// `digest` is deliberately empty until Coding 006 produces and verifies the
/// image. An empty digest is not a pin: [`CodingImagePin::is_pinned`] returns
/// `false`, the `build_software` tool is not advertised, and nothing is pulled
/// or booted. The owner's Settings card shows the same state. A later closure
/// pins the digest in one place here; tests inject a pinned image through
/// [`CodingImage::with_pin`] instead of editing this constant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodingImagePin {
    pub reference: &'static str,
    pub digest: &'static str,
    pub size_bytes: u64,
}

impl CodingImagePin {
    /// True only when a digest was recorded. A reference alone never counts:
    /// the image must be the one that was built and verified.
    pub fn is_pinned(&self) -> bool {
        let digest = self.digest.trim();
        !digest.is_empty() && digest.starts_with("sha256:") && digest.len() == 71
    }

    /// The reference the helper receives. The image store matches references by
    /// exact string, so the tag is passed as stored and the digest is enforced
    /// separately with `--image-digest`: the helper resolves the tag in its own
    /// store, verifies the digest and refuses to boot on a mismatch. That keeps
    /// a substituted or retagged image from ever starting.
    pub fn spawn_reference(&self) -> String {
        self.reference.to_owned()
    }
}

/// The pinned coding image, built from CodeGG commit `1ca8f7b01` — the commit
/// that carries the embedding host mode — as a single-layer OCI import, local
/// only. The guest command is `codegg host --stdio`; the image ships no relay
/// and no seed content, and the pre-008 digest is gone.
///
/// Measured on the verifying host: `cargo build --release --locked` with
/// `profile.release.lto=false` and `codegen-units=16` in a 6 vCPU / 12 GiB
/// Linux arm64 VM. The single-layer import was byte-identical across repeated
/// imports of the same rootfs. The in-VM verification reports 52 PASS / 0 FAIL
/// and asserts `initialize` answers `apiVersion: 1`.
/// `runtime/eggui-coding-image/README.md` is the operational reference.
///
/// Rebuilt on 2026-11-13 from CodeGG main and the same base image digests.
/// The image digest changed because the rootfs stage installs Debian packages
/// by name and that apt layer is not pinned; the rebuilt image was re-verified
/// (52 PASS / 0 FAIL, including one real tool call) and re-pinned here. A
/// rebuild on another day can produce another digest for the same reason.
pub const CODING_IMAGE: CodingImagePin = CodingImagePin {
    reference: "localhost/codegg-coding:0.1.0",
    digest: "sha256:901a13881679693b906058ce17c0947f782deb7e180d1e21e092c6cdfac97c34",
    size_bytes: 264_663_323,
};

/// The guest process: CodeGG's embedding host over stdio. There is no ACP
/// adapter, no approval/sandbox flag pair (they travel in `session/open`) and no
/// shell wrapper, because the descriptor must reach the child on stdin alone.
pub const CODEGG_GUEST_COMMAND: [&str; 3] = ["/usr/local/bin/codegg", "host", "--stdio"];

/// The guest user's home.
pub const CODEGG_GUEST_HOME: &str = "/home/agent";
/// The guest directory attachment inputs are copied into.
pub const CODEGG_INPUT_DIR: &str = "inputs";

/// How long the watchdog is extended after the first coding call of a run.
pub const CODING_DEADLINE_MS: i64 = 30 * 60 * 1000;
/// Hard per-run ceiling on coding wall time.
pub const CODING_MAX_WALL_MS: i64 = 45 * 60 * 1000;
/// The shortest useful per-call allowance; a call below it is refused rather
/// than started against the deadline.
pub const CODING_MIN_CALL_SECONDS: u64 = 60;
/// Default per-call prompt timeout (Settings override range is 60–3600).
pub const DEFAULT_CODING_TURN_TIMEOUT_SECONDS: u64 = 1_800;
/// Default per-run call budget (Settings override range is 1–5).
pub const DEFAULT_CODING_MAX_CALLS: u32 = 3;
/// The separator between a connection id and a model id in `coding_model`.
/// A double colon keeps model ids containing `/` unambiguous.
pub const CODING_MODEL_SEPARATOR: &str = "::";
/// The documented CodeGG default agent.
pub const DEFAULT_CODING_AGENT: &str = "build";

/// The row the watchdog uses: the ordinary ten-minute window, extended to the
/// coding deadline when a call asked for more time. Pure so the extension is
/// testable without a clock.
pub fn coding_watchdog_at(started_at_ms: i64, coding_deadline_ms: Option<i64>) -> i64 {
    let base = started_at_ms.saturating_add(eggui_store::SCHEDULED_TASK_RUN_WATCHDOG_MS);
    match coding_deadline_ms {
        Some(deadline) => base.max(deadline),
        None => base,
    }
}

/// The per-call allowance: the configured timeout, clamped to the run's wall
/// budget and to the coding deadline. `None` means the call cannot finish
/// before the deadline and must be refused with `coding_deadline_reached`.
pub fn coding_call_budget_seconds(
    configured_seconds: u64,
    wall_remaining_ms: i64,
    deadline_remaining_ms: Option<i64>,
) -> Option<u64> {
    let mut seconds = configured_seconds.clamp(CODING_MIN_CALL_SECONDS, 3_600);
    if wall_remaining_ms <= 0 {
        return None;
    }
    seconds = seconds.min((wall_remaining_ms / 1_000) as u64);
    if let Some(remaining) = deadline_remaining_ms {
        if remaining <= 0 {
            return None;
        }
        seconds = seconds.min((remaining / 1_000) as u64);
    }
    (seconds >= CODING_MIN_CALL_SECONDS).then_some(seconds)
}

/// The default runtime manifest.
///
/// It pins exactly what a verified boot produced on this host: the Kata 4.3.1
/// arm64 kernel and Apple's `vminit` initfs at the `Containerization` commit the
/// helper is built against. Every value here is checked on install; a mismatch
/// refuses to start rather than booting an unverified VM.
pub fn default_manifest() -> RuntimeManifest {
    RuntimeManifest {
        format_version: 1,
        helper_version: "0.1.1".to_owned(),
        containerization_commit: CONTAINERIZATION_COMMIT.to_owned(),
        kernel: KernelPin {
            url: "https://github.com/kata-containers/kata-containers/releases/download/4.3.1/kata-static-4.3.1-arm64.tar.zst".to_owned(),
            archive_sha256: "2c5bf7cde334ad5307d482f45cceda496f91c9b6b96f5278c47f4f4eac1bbae6".to_owned(),
            member: "opt/kata/share/kata-containers/vmlinux-6.18.56-208".to_owned(),
            sha256: "dece388830720fe8bddb41552fff5f486240aeece5acc0aebc1812761e3e3f66".to_owned(),
            size_bytes: 18_883_072,
            version: "6.18.56".to_owned(),
            license: "GPL-2.0-only".to_owned(),
            source_url: "https://github.com/kata-containers/kata-containers".to_owned(),
        },
        initfs: InitfsPin {
            reference: "ghcr.io/apple/containerization/vminit:0.54.0".to_owned(),
            digest: "sha256:ab76bf71fbedcbf67a54dc5f37b0acefd68b1ba090d93f752f8e27c9961a685c".to_owned(),
            version: "0.54.0".to_owned(),
            license: "Apache-2.0".to_owned(),
            source_url: "https://github.com/apple/containerization".to_owned(),
        },
    }
}

#[cfg(test)]
mod check_runner_tests;
#[cfg(test)]
mod supervisor_tests;
#[cfg(test)]
mod tools_tests;
