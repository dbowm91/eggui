//! Workspace allocation and path confinement for Coding M002.
//!
//! A workspace is `<data_dir>/coding/workspaces/<id>/` containing a mountable
//! `root` and a persistent `home.ext4` image. The server allocates both; the
//! owner never supplies a path.
//!
//! Every file API call takes a *relative* path. [`WorkspacePaths`] validates it
//! once, rejects absolute paths, `..`, NUL and any symlink in an intermediate
//! component, and returns a host path for the supervisor only. Nothing in this
//! module formats a host path into an error or a response.

use std::{
    path::{Component, Path, PathBuf},
    time::UNIX_EPOCH,
};

use serde::Serialize;

/// The directory under a workspace that is mounted at `/workspace`.
pub const WORKSPACE_ROOT_NAME: &str = "root";
/// The persistent home image; the helper creates it on first boot.
pub const WORKSPACE_HOME_NAME: &str = "home.ext4";

/// The probe file is written and read inside the guest's `/workspace`.
pub const PROBE_FILE_NAME: &str = ".eggui-probe";
/// The exact line the probe writes into that file.
pub const PROBE_MARKER: &str = "eggui-probe: ok";

/// The M002 long-lived guest process. One constant so the coding milestones can
/// swap in `["/usr/local/bin/codegg", "host", "--stdio"]` without touching the
/// lifecycle code.
pub const WORKSPACE_COMMAND: [&str; 3] = ["/bin/sh", "-lc", "sleep infinity"];

/// The M001 qualification image. The reference lives here, and only here, so
/// M003 replaces it with the pinned coding image in one place.
pub const WORKSPACE_IMAGE: &str = "docker.io/library/node:22-bookworm-slim";

/// Bots M027: the image a check workspace runs in.
///
/// A check needs a shell and Python 3 and nothing else, so it gets its own
/// image instead of borrowing the coding workspace image: the M001
/// `node:22-bookworm-slim` image ships no interpreter, and a Python check in it
/// exits 127 before its first line runs. Keeping the two references separate
/// means a coding image change cannot silently take Python away from checks,
/// and a check image cannot change what a coding workspace contains.
pub const CHECK_WORKSPACE_IMAGE: &str = "docker.io/library/python:3.12-slim";

/// The one-shot probe command. It writes the marker into `/workspace` and
/// prints it, so both the guest and the host can verify the same file.
pub const PROBE_COMMAND: [&str; 3] = [
    "/bin/sh",
    "-lc",
    "printf 'eggui-probe: ok\\n' > /workspace/.eggui-probe && cat /workspace/.eggui-probe",
];

/// Build artifacts the manager may remove on request. Bounded and fixed: the
/// server never accepts an arbitrary artifact pattern.
pub const ARTIFACT_DIRECTORIES: [&str; 7] = [
    "node_modules",
    "dist",
    "build",
    "target",
    ".venv",
    "__pycache__",
    ".cache",
];

/// One directory listing entry. Symlinks are listed but never followed.
#[derive(Debug, Clone, Serialize)]
pub struct WorkspaceEntry {
    pub name: String,
    pub kind: &'static str,
    pub bytes: u64,
    pub modified_at_ms: Option<i64>,
}

/// Why a workspace path was refused. The wire code is stable and path-free.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathError {
    /// Absolute path, `..`, NUL or a symlink escape.
    Invalid,
    /// The path (or an intermediate directory) does not exist.
    NotFound,
    /// An intermediate component exists but is not a directory.
    NotADirectory,
}

impl PathError {
    pub fn code(self) -> &'static str {
        match self {
            Self::NotFound | Self::NotADirectory => "invalid_workspace_path",
            Self::Invalid => "invalid_workspace_path",
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::Invalid => "A workspace path must stay inside the workspace.",
            Self::NotFound => "That path does not exist in the workspace.",
            Self::NotADirectory => "That path is not a directory.",
        }
    }
}

/// The host directory pair allocated for one workspace.
#[derive(Debug, Clone)]
pub struct WorkspaceLayout {
    base: PathBuf,
}

impl WorkspaceLayout {
    pub fn new(workspaces_dir: &Path, id: &str) -> Self {
        Self {
            base: workspaces_dir.join(id),
        }
    }

    pub fn base(&self) -> &Path {
        &self.base
    }

    pub fn root(&self) -> PathBuf {
        self.base.join(WORKSPACE_ROOT_NAME)
    }

    pub fn home(&self) -> PathBuf {
        self.base.join(WORKSPACE_HOME_NAME)
    }

    /// Create `base/` and `root/`, both `0700`. `home.ext4` is created by the
    /// helper on first run and is never created here.
    pub fn create(&self) -> std::io::Result<()> {
        let result = (|| {
            create_private_dir(&self.base)?;
            create_private_dir(&self.root())?;
            Ok(())
        })();
        if result.is_err() {
            // A partial allocation must not linger as a half-workspace.
            let _ = std::fs::remove_dir_all(&self.base);
        }
        result
    }

    /// Remove the whole workspace directory. A missing directory is success.
    pub fn remove(&self) -> std::io::Result<()> {
        match std::fs::remove_dir_all(&self.base) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }
}

/// Create a directory tree with mode `0700`, tightening an existing directory.
pub fn create_private_dir(path: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Component-wise containment. A string prefix test would confuse
/// `/workspaces/ab` with `/workspaces/abc`; this never does.
pub fn path_is_within(root: &Path, candidate: &Path) -> bool {
    let mut root_components = root.components();
    for component in candidate.components() {
        match root_components.next() {
            Some(expected) if expected == component => {}
            // The candidate is deeper than the root; every remaining
            // component is below the root by construction.
            None => {}
            _ => return false,
        }
    }
    root_components.next().is_none()
}

/// A canonical workspace root plus the guard that keeps relative paths inside
/// it. The guard is created once per operation, after the root is known to
/// exist.
#[derive(Debug, Clone)]
pub struct WorkspacePaths {
    root: PathBuf,
}

impl WorkspacePaths {
    pub fn new(root: PathBuf) -> Result<Self, PathError> {
        let root = std::fs::canonicalize(&root).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                PathError::NotFound
            } else {
                PathError::Invalid
            }
        })?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Resolve a relative path below the root. The final component may be a
    /// symlink or may not exist; intermediate components may not be symlinks.
    pub fn resolve(&self, relative: &str) -> Result<PathBuf, PathError> {
        if relative.contains('\0') {
            return Err(PathError::Invalid);
        }
        let candidate = Path::new(relative);
        if candidate.is_absolute() {
            return Err(PathError::Invalid);
        }
        let mut names: Vec<&std::ffi::OsStr> = Vec::new();
        for component in candidate.components() {
            match component {
                Component::Normal(name) => names.push(name),
                Component::CurDir => {}
                Component::ParentDir => return Err(PathError::Invalid),
                Component::RootDir | Component::Prefix(_) => return Err(PathError::Invalid),
            }
        }
        let mut current = self.root.clone();
        for (index, name) in names.iter().enumerate() {
            current.push(name);
            if index + 1 == names.len() {
                break;
            }
            let metadata = std::fs::symlink_metadata(&current).map_err(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    PathError::NotFound
                } else {
                    PathError::Invalid
                }
            })?;
            if metadata.file_type().is_symlink() {
                return Err(PathError::Invalid);
            }
            if !metadata.is_dir() {
                return Err(PathError::NotADirectory);
            }
            let canonical = std::fs::canonicalize(&current).map_err(|_| PathError::Invalid)?;
            if !path_is_within(&self.root, &canonical) {
                return Err(PathError::Invalid);
            }
        }
        Ok(current)
    }

    /// Resolve a path that must exist and must not be the root itself.
    pub fn resolve_existing(&self, relative: &str) -> Result<PathBuf, PathError> {
        let path = self.resolve(relative)?;
        if path == self.root {
            return Err(PathError::Invalid);
        }
        std::fs::symlink_metadata(&path).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                PathError::NotFound
            } else {
                PathError::Invalid
            }
        })?;
        Ok(path)
    }
}

/// Delete one entry. A symlink is removed as a link; its target is untouched.
pub fn delete_entry(path: &Path) -> std::io::Result<()> {
    let metadata = std::fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        std::fs::remove_file(path)
    } else {
        std::fs::remove_dir_all(path)
    }
}

/// At most 500 entries and 8 MiB of names per response.
pub const MAX_LISTING_ENTRIES: usize = 500;
pub const MAX_LISTING_NAME_BYTES: usize = 8 * 1024 * 1024;

/// List one directory without following symlinks.
pub fn list_directory(path: &Path) -> std::io::Result<(Vec<WorkspaceEntry>, bool)> {
    let mut entries = Vec::new();
    let mut truncated = false;
    let mut name_bytes = 0usize;
    for entry in std::fs::read_dir(path)? {
        let entry = entry?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            // A name the API cannot round-trip is not advertised.
            continue;
        };
        if entries.len() >= MAX_LISTING_ENTRIES
            || name_bytes.saturating_add(name.len()) > MAX_LISTING_NAME_BYTES
        {
            truncated = true;
            break;
        }
        name_bytes += name.len();
        // `DirEntry::metadata` is `lstat`: a symlink is never traversed here.
        let metadata = entry.metadata()?;
        let file_type = metadata.file_type();
        let kind = if file_type.is_symlink() {
            "symlink"
        } else if file_type.is_dir() {
            "dir"
        } else {
            "file"
        };
        let bytes = if kind == "dir" { 0 } else { metadata.len() };
        let modified_at_ms = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|elapsed| elapsed.as_millis() as i64);
        entries.push(WorkspaceEntry {
            name,
            kind,
            bytes,
            modified_at_ms,
        });
    }
    entries.sort_by(|left, right| left.name.cmp(&right.name));
    Ok((entries, truncated))
}

/// Apparent bytes under the workspace root.
///
/// The plan names `du -sb`. GNU `du` supports it; the BSD `du` on macOS does
/// not, so a failure falls back to an equivalent walk that never follows a
/// symlink. Both count directory inodes, so the number is stable across hosts.
pub async fn directory_bytes(root: &Path) -> u64 {
    if let Ok(output) = tokio::process::Command::new("du")
        .arg("-sb")
        .arg(root)
        .output()
        .await
        && output.status.success()
        && let Some(bytes) = String::from_utf8_lossy(&output.stdout)
            .split_whitespace()
            .next()
            .and_then(|value| value.parse::<u64>().ok())
    {
        return bytes;
    }
    walk_bytes(root).unwrap_or(0)
}

fn walk_bytes(path: &Path) -> std::io::Result<u64> {
    let metadata = std::fs::symlink_metadata(path)?;
    let mut total = metadata.len();
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        for entry in std::fs::read_dir(path)? {
            let Ok(entry) = entry else { continue };
            total = total.saturating_add(walk_bytes(&entry.path()).unwrap_or(0));
        }
    }
    Ok(total)
}

/// The bounded changed-file list for one coding turn.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChangedPaths {
    pub paths: Vec<String>,
    pub truncated: bool,
    /// False when the workspace is not a git repository or `git` is absent. The
    /// result then says so instead of claiming nothing changed.
    pub available: bool,
}

/// Read `git status --porcelain` for the workspace root, host-side, with a
/// bounded timeout and a bounded path list. This only reads; it never stages,
/// commits or rewrites anything CodeGG produced.
pub async fn changed_paths(root: &Path, limit: usize) -> ChangedPaths {
    let output = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        tokio::process::Command::new("git")
            .arg("-C")
            .arg(root)
            .arg("status")
            .arg("--porcelain=v1")
            .arg("-z")
            .arg("--untracked-files=normal")
            .output(),
    )
    .await;
    let Ok(Ok(output)) = output else {
        return ChangedPaths::default();
    };
    if !output.status.success() || output.stdout.len() > 256 * 1024 {
        return ChangedPaths::default();
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut entries = text.split('\0').filter(|entry| !entry.is_empty());
    let mut changed = ChangedPaths {
        available: true,
        ..ChangedPaths::default()
    };
    while let Some(entry) = entries.next() {
        if entry.len() < 4 {
            continue;
        }
        let status = &entry[..2];
        let path = entry[3..].trim();
        if status.starts_with('R') || status.starts_with('C') {
            // A rename records the destination first and the source second.
            let _ = entries.next();
        }
        if path.is_empty() {
            continue;
        }
        if changed.paths.len() >= limit {
            changed.truncated = true;
            break;
        }
        changed.paths.push(path.chars().take(500).collect());
    }
    changed
}

/// Names only from `.eggui/artifacts.json`, bounded and never trusted. A
/// missing or unreadable manifest returns `None`; validation is Coding M004.
pub fn read_artifact_manifest(root: &Path, limit: usize) -> Option<Vec<String>> {
    let path = root.join(".eggui").join("artifacts.json");
    let metadata = std::fs::symlink_metadata(&path).ok()?;
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() > 64 * 1024 {
        return None;
    }
    let raw = std::fs::read_to_string(&path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&raw).ok()?;
    // Coding M003 wrote `{"artifacts":[...]}`; Coding M004 writes
    // `{"version":1,"deliverables":[...]}`. Both are read here so the compact
    // tool result keeps naming the deliverables either way.
    let entries = match &value {
        serde_json::Value::Array(entries) => entries.as_slice(),
        serde_json::Value::Object(object) => object
            .get("deliverables")
            .or_else(|| object.get("artifacts"))
            .and_then(serde_json::Value::as_array)
            .map(Vec::as_slice)?,
        _ => return None,
    };
    let mut names = Vec::new();
    for entry in entries {
        if names.len() >= limit {
            break;
        }
        let name = entry
            .get("name")
            .and_then(serde_json::Value::as_str)
            .or_else(|| entry.get("path").and_then(serde_json::Value::as_str))
            .or_else(|| entry.get("title").and_then(serde_json::Value::as_str))
            .map(str::trim)
            .filter(|name| !name.is_empty());
        let Some(name) = name else {
            continue;
        };
        let name = name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(name)
            .chars()
            .filter(|character| !character.is_control())
            .take(120)
            .collect::<String>();
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    Some(names)
}

/// One file copied into `/workspace/inputs/` before the prompt.
#[derive(Debug, Clone)]
pub struct StagedInput {
    pub name: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageError {
    pub name: String,
}

/// Copy attachment bytes into the workspace's `inputs` directory with
/// sanitized names. A single failure removes the whole directory, so a turn
/// never starts with a partial input set.
pub fn stage_inputs(root: &Path, inputs: &[StagedInput]) -> Result<Vec<String>, StageError> {
    let directory = root.join("inputs");
    let _ = std::fs::remove_dir_all(&directory);
    if inputs.is_empty() {
        return Ok(Vec::new());
    }
    let fail = |name: &str| StageError {
        name: name.to_owned(),
    };
    create_private_dir(&directory).map_err(|_| fail("inputs"))?;
    let mut used: Vec<String> = Vec::new();
    let mut guest_paths = Vec::new();
    for input in inputs {
        if input.bytes.len() > 16 * 1024 * 1024 {
            let _ = std::fs::remove_dir_all(&directory);
            return Err(fail(&input.name));
        }
        let name = unique_input_name(&sanitize_input_name(&input.name), &used);
        let path = directory.join(&name);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        let mut file = match options.open(&path) {
            Ok(file) => file,
            Err(_) => {
                let _ = std::fs::remove_dir_all(&directory);
                return Err(fail(&input.name));
            }
        };
        use std::io::Write as _;
        if file.write_all(&input.bytes).is_err() || file.sync_all().is_err() {
            let _ = std::fs::remove_dir_all(&directory);
            return Err(fail(&input.name));
        }
        used.push(name.clone());
        guest_paths.push(format!("/workspace/inputs/{name}"));
    }
    Ok(guest_paths)
}

/// One path component: no separators, no leading dot, at most 80 bytes, with
/// the extension preserved when there is one.
pub fn sanitize_input_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let trimmed = base.trim().trim_start_matches('.');
    let mut cleaned: String = trimmed
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .take(80)
        .collect();
    if cleaned.is_empty() {
        cleaned.push_str("input");
    }
    cleaned
}

fn unique_input_name(name: &str, used: &[String]) -> String {
    if !used.iter().any(|existing| existing == name) {
        return name.to_owned();
    }
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() && !extension.is_empty() => {
            (stem.to_owned(), format!(".{extension}"))
        }
        _ => (name.to_owned(), String::new()),
    };
    for index in 2..1_000 {
        let candidate = format!("{stem}-{index}{extension}");
        if !used.iter().any(|existing| existing == &candidate) {
            return candidate;
        }
    }
    format!("{stem}-{}{extension}", used.len() + 1)
}

/// Bytes of the persistent home image, or zero before the first boot.
pub async fn home_bytes(home: &Path) -> u64 {
    tokio::fs::metadata(home)
        .await
        .map(|metadata| metadata.len())
        .unwrap_or(0)
}

/// True when the probe process printed the marker it wrote into the file.
pub fn parse_probe_output(stdout: &str) -> bool {
    stdout.lines().any(|line| line.trim() == PROBE_MARKER)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    struct Fixture {
        _directory: tempfile::TempDir,
        root: PathBuf,
    }

    fn fixture() -> Fixture {
        let directory = tempfile::tempdir().unwrap();
        let layout = WorkspaceLayout::new(directory.path(), "ws");
        layout.create().unwrap();
        Fixture {
            root: layout.root(),
            _directory: directory,
        }
    }

    #[test]
    fn layout_creates_a_private_root_and_home_without_a_seed_directory() {
        let fixture = fixture();
        let metadata = std::fs::metadata(&fixture.root).unwrap();
        assert_eq!(metadata.permissions().mode() & 0o777, 0o700);
        assert!(fixture.root.is_dir());
        assert!(!fixture.root.parent().unwrap().join("home.ext4").exists());
        assert!(
            !fixture.root.parent().unwrap().join("seed").exists(),
            "a workspace must not allocate a seed directory"
        );
    }

    #[test]
    fn path_guard_rejects_escapes_and_sibling_prefixes() {
        let fixture = fixture();
        let guard = WorkspacePaths::new(fixture.root.clone()).unwrap();
        std::fs::write(fixture.root.join("file.txt"), b"hi").unwrap();
        std::fs::create_dir(fixture.root.join("sub")).unwrap();
        std::fs::write(fixture.root.join("sub/inner.txt"), b"inner").unwrap();

        assert_eq!(
            guard.resolve("file.txt").unwrap(),
            guard.root().join("file.txt")
        );
        assert_eq!(
            guard.resolve("sub/./inner.txt").unwrap(),
            guard.root().join("sub/inner.txt")
        );
        assert_eq!(guard.resolve("").unwrap(), guard.root());
        for bad in [
            "../escape",
            "sub/../../escape",
            "/etc/passwd",
            "/workspaces/ab",
            "file.txt\0",
            "..",
        ] {
            assert!(guard.resolve(bad).is_err(), "{bad} must be refused");
        }
        assert!(guard.resolve("missing/inner.txt").is_err());
        assert!(guard.resolve("file.txt/child").is_err());

        // The sibling-prefix case: a root ending in `ab` must not accept
        // `/workspaces/abc`, and the containment helper is component based.
        assert!(path_is_within(
            Path::new("/workspaces/ab"),
            Path::new("/workspaces/ab/child")
        ));
        assert!(path_is_within(
            Path::new("/workspaces/ab"),
            Path::new("/workspaces/ab")
        ));
        assert!(!path_is_within(
            Path::new("/workspaces/ab"),
            Path::new("/workspaces/abc")
        ));
        assert!(!path_is_within(
            Path::new("/workspaces/ab"),
            Path::new("/workspaces")
        ));
    }

    #[test]
    fn path_guard_refuses_a_symlink_escape_but_deletes_the_link_only() {
        let fixture = fixture();
        let guard = WorkspacePaths::new(fixture.root.clone()).unwrap();
        let outside = fixture.root.parent().unwrap().join("outside");
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("secret.txt"), b"secret").unwrap();
        symlink(&outside, fixture.root.join("escape")).unwrap();
        symlink(outside.join("secret.txt"), fixture.root.join("secret-link")).unwrap();

        assert_eq!(
            guard.resolve("secret-link").unwrap(),
            guard.root().join("secret-link"),
            "the final component may be a link; the guard does not follow it"
        );
        assert!(guard.resolve("escape/secret.txt").is_err());
        assert!(guard.resolve("escape/nested").is_err());

        let link = guard.resolve_existing("secret-link").unwrap();
        delete_entry(&link).unwrap();
        assert!(!fixture.root.join("secret-link").exists());
        assert!(
            outside.join("secret.txt").exists(),
            "deleting a symlink never deletes its target"
        );

        delete_entry(&guard.resolve_existing("escape").unwrap()).unwrap();
        assert!(!fixture.root.join("escape").exists());
        assert!(outside.is_dir());
    }

    #[test]
    fn listing_is_bounded_sorted_and_does_not_follow_links() {
        let fixture = fixture();
        std::fs::write(fixture.root.join("b.txt"), b"bb").unwrap();
        std::fs::create_dir(fixture.root.join("a")).unwrap();
        symlink("/etc", fixture.root.join("etc-link")).unwrap();
        let (entries, truncated) = list_directory(&fixture.root).unwrap();
        assert!(!truncated);
        let names = entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(names, vec!["a", "b.txt", "etc-link"]);
        assert_eq!(entries[0].kind, "dir");
        assert_eq!(entries[1].kind, "file");
        assert_eq!(entries[1].bytes, 2);
        assert_eq!(entries[2].kind, "symlink");
        assert!(entries[1].modified_at_ms.is_some());

        for index in 0..(MAX_LISTING_ENTRIES + 5) {
            std::fs::write(fixture.root.join(format!("f{index:04}")), b"").unwrap();
        }
        let (entries, truncated) = list_directory(&fixture.root).unwrap();
        assert_eq!(entries.len(), MAX_LISTING_ENTRIES);
        assert!(truncated);
    }

    #[test]
    fn probe_output_is_parsed_exactly() {
        assert!(parse_probe_output("eggui-probe: ok\n"));
        assert!(parse_probe_output("noise\n  eggui-probe: ok  \n"));
        assert!(!parse_probe_output("eggui-probe: failed\n"));
        assert!(!parse_probe_output(""));
    }

    #[tokio::test]
    async fn measured_bytes_cover_the_root_and_the_home() {
        let fixture = fixture();
        std::fs::write(fixture.root.join("one.bin"), vec![0u8; 1_024]).unwrap();
        std::fs::create_dir(fixture.root.join("nested")).unwrap();
        std::fs::write(fixture.root.join("nested/two.bin"), vec![0u8; 2_048]).unwrap();
        let bytes = directory_bytes(&fixture.root).await;
        assert!(bytes >= 3_072, "the walk sees both files: {bytes}");
        let home = fixture.root.parent().unwrap().join(WORKSPACE_HOME_NAME);
        assert_eq!(home_bytes(&home).await, 0);
        std::fs::write(&home, vec![0u8; 512]).unwrap();
        assert_eq!(home_bytes(&home).await, 512);
    }
}
