//! Coding workspace allocation and path confinement.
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
    ffi::{CStr, CString},
    fs::File,
    io::Read as _,
    os::fd::AsRawFd,
    path::{Component, Path, PathBuf},
    sync::Arc,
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

/// The long-lived guest process. One constant so the coding paths can
/// swap in `["/usr/local/bin/codegg", "host", "--stdio"]` without touching the
/// lifecycle code.
pub const WORKSPACE_COMMAND: [&str; 3] = ["/bin/sh", "-lc", "sleep infinity"];

/// The qualification image. The reference lives here, and only here, so the
/// pinned coding image replaces it in one place.
pub const WORKSPACE_IMAGE: &str = "docker.io/library/node:22-bookworm-slim";

/// The image a check workspace runs in.
///
/// A check needs a shell and Python 3 and nothing else, so it gets its own
/// image instead of borrowing the coding workspace image: the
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
    root_fd: Arc<File>,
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
        let root_fd = open_root_directory(&root).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                PathError::NotFound
            } else {
                PathError::Invalid
            }
        })?;
        Ok(Self {
            root,
            root_fd: Arc::new(root_fd),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Resolve a relative path below the pinned root descriptor. The final
    /// component may be a symlink or may not exist; intermediate components
    /// are opened with O_NOFOLLOW and the leaf is inspected with fstatat.
    pub fn resolve(&self, relative: &str) -> Result<PathBuf, PathError> {
        let components = fd_components(relative)?;
        let mut current = self.root.clone();
        if let Some((leaf, parents)) = components.split_last() {
            let parent = self.open_directory_components(parents)?;
            entry_metadata_at(&parent, leaf).map_err(|error| fd_path_error(&error, true))?;
            for component in &components {
                current.push(component.to_string_lossy().as_ref());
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
        let (parent, name) = self.open_parent(relative)?;
        entry_metadata_at(&parent, &name)
            .map_err(|error| fd_path_error(&error, true))?
            .ok_or(PathError::NotFound)?;
        Ok(path)
    }

    /// Open a workspace-relative regular file without following any component.
    pub fn open_file(&self, relative: &str) -> Result<File, PathError> {
        let components = fd_components(relative)?;
        let (name, parents) = components.split_last().ok_or(PathError::Invalid)?;
        let directory = self.open_directory_components(parents)?;
        open_file_at(&directory, name).map_err(|error| {
            if error.kind() == std::io::ErrorKind::InvalidInput {
                PathError::NotFound
            } else {
                fd_path_error(&error, true)
            }
        })
    }

    /// Open a workspace-relative directory by traversing from the pinned root fd.
    pub fn open_directory(&self, relative: &str) -> Result<File, PathError> {
        let components = fd_components(relative)?;
        self.open_directory_components(&components)
    }

    /// Open the verified parent of a write/delete target and return its leaf name.
    pub fn open_parent(&self, relative: &str) -> Result<(File, CString), PathError> {
        let components = fd_components(relative)?;
        let (name, parents) = components.split_last().ok_or(PathError::Invalid)?;
        Ok((self.open_directory_components(parents)?, name.clone()))
    }

    fn open_directory_components(&self, components: &[CString]) -> Result<File, PathError> {
        let mut directory = self.root_fd.try_clone().map_err(|_| PathError::Invalid)?;
        for name in components {
            // Inspect every intermediate entry with fstatat before opening it so
            // a symlink is refused as an invalid path on every platform,
            // independent of how openat reports O_NOFOLLOW | O_DIRECTORY.
            let metadata = entry_metadata_at(&directory, name)
                .map_err(|error| fd_path_error(&error, false))?
                .ok_or(PathError::NotFound)?;
            if metadata.is_symlink {
                return Err(PathError::Invalid);
            }
            if !metadata.is_dir {
                return Err(PathError::NotADirectory);
            }
            directory = open_directory_at(&directory, name)
                .map_err(|error| fd_path_error(&error, false))?;
        }
        Ok(directory)
    }

    /// Create missing parent directories using the pinned root descriptor.
    pub fn create_parent_directories(&self, relative: &str) -> Result<(), PathError> {
        let components = fd_components(relative)?;
        if components.is_empty() || components.len() > 64 {
            return Err(PathError::Invalid);
        }
        let mut directory = self.root_fd.try_clone().map_err(|_| PathError::Invalid)?;
        for name in components.iter().take(components.len() - 1) {
            match open_directory_at(&directory, name) {
                Ok(next) => directory = next,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    match mkdir_at(&directory, name) {
                        Ok(()) => {}
                        Err(create_error)
                            if create_error.kind() == std::io::ErrorKind::AlreadyExists => {}
                        Err(create_error) => return Err(fd_path_error(&create_error, false)),
                    }
                    directory = open_directory_at(&directory, name)
                        .map_err(|error| fd_path_error(&error, false))?;
                }
                Err(error) => return Err(fd_path_error(&error, false)),
            }
        }
        Ok(())
    }

    /// Remove one file, symlink, or empty directory without following the leaf.
    pub fn remove_entry(&self, relative: &str) -> Result<(), PathError> {
        let (parent, name) = self.open_parent(relative)?;
        let metadata = entry_metadata_at(&parent, &name)
            .map_err(|error| fd_path_error(&error, true))?
            .ok_or(PathError::NotFound)?;
        let _ = metadata;
        let mut removed = 0usize;
        delete_entry_at(&parent, &name, 0, &mut removed)
            .map_err(|error| fd_path_error(&error, true))
    }
}

#[derive(Debug, Clone, Copy)]
pub struct WorkspaceFdMetadata {
    pub is_symlink: bool,
    pub is_dir: bool,
    pub is_file: bool,
    pub len: u64,
    pub modified_at_ms: Option<i64>,
}

fn fd_components(relative: &str) -> Result<Vec<CString>, PathError> {
    if relative.contains('\0') {
        return Err(PathError::Invalid);
    }
    let path = Path::new(relative);
    if path.is_absolute() {
        return Err(PathError::Invalid);
    }
    let mut components = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(name) => {
                #[cfg(unix)]
                {
                    use std::os::unix::ffi::OsStrExt as _;
                    components.push(CString::new(name.as_bytes()).map_err(|_| PathError::Invalid)?);
                }
                #[cfg(not(unix))]
                {
                    components.push(
                        CString::new(name.to_string_lossy().as_bytes())
                            .map_err(|_| PathError::Invalid)?,
                    );
                }
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(PathError::Invalid);
            }
        }
    }
    Ok(components)
}

fn open_root_directory(path: &Path) -> std::io::Result<File> {
    #[cfg(unix)]
    {
        use std::os::unix::{ffi::OsStrExt as _, io::FromRawFd as _};
        let path = CString::new(path.as_os_str().as_bytes())
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
        let fd = unsafe {
            libc::open(
                path.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(unsafe { File::from_raw_fd(fd) })
    }
    #[cfg(not(unix))]
    {
        File::open(path)
    }
}

fn fd_path_error(error: &std::io::Error, final_component: bool) -> PathError {
    match error.raw_os_error() {
        Some(libc::ENOENT) => PathError::NotFound,
        Some(libc::ENOTDIR) => PathError::NotADirectory,
        Some(libc::ELOOP) if final_component => PathError::NotFound,
        Some(libc::ELOOP) => PathError::Invalid,
        _ if error.kind() == std::io::ErrorKind::NotFound => PathError::NotFound,
        _ => PathError::Invalid,
    }
}

fn openat_file(directory: &File, name: &CStr, flags: i32, mode: u32) -> std::io::Result<File> {
    #[cfg(unix)]
    {
        use std::os::unix::io::FromRawFd as _;
        let fd = unsafe {
            libc::openat(
                directory.as_raw_fd(),
                name.as_ptr(),
                flags | libc::O_CLOEXEC | libc::O_NOFOLLOW,
                mode as libc::c_uint,
            )
        };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(unsafe { File::from_raw_fd(fd) })
    }
    #[cfg(not(unix))]
    {
        let _ = (directory, name, flags, mode);
        Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
    }
}

pub fn open_directory_at(directory: &File, name: &CStr) -> std::io::Result<File> {
    openat_file(directory, name, libc::O_RDONLY | libc::O_DIRECTORY, 0)
}

pub fn open_file_at(directory: &File, name: &CStr) -> std::io::Result<File> {
    let file = openat_file(directory, name, libc::O_RDONLY, 0)?;
    if !file.metadata()?.is_file() {
        return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput));
    }
    Ok(file)
}

pub fn create_file_at(directory: &File, name: &CStr) -> std::io::Result<File> {
    openat_file(
        directory,
        name,
        libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL,
        0o600,
    )
}

pub fn append_file_at(directory: &File, name: &CStr) -> std::io::Result<File> {
    let file = openat_file(directory, name, libc::O_WRONLY | libc::O_APPEND, 0)?;
    if !file.metadata()?.is_file() {
        return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput));
    }
    Ok(file)
}

pub fn entry_metadata_at(
    directory: &File,
    name: &CStr,
) -> std::io::Result<Option<WorkspaceFdMetadata>> {
    #[cfg(unix)]
    {
        let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
        let result = unsafe {
            libc::fstatat(
                directory.as_raw_fd(),
                name.as_ptr(),
                stat.as_mut_ptr(),
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        if result != 0 {
            let error = std::io::Error::last_os_error();
            return if error.kind() == std::io::ErrorKind::NotFound {
                Ok(None)
            } else {
                Err(error)
            };
        }
        let stat = unsafe { stat.assume_init() };
        let mode = stat.st_mode as libc::mode_t;
        let is_symlink = mode & libc::S_IFMT == libc::S_IFLNK;
        let is_dir = mode & libc::S_IFMT == libc::S_IFDIR;
        let is_file = mode & libc::S_IFMT == libc::S_IFREG;
        let modified_at_ms = (stat.st_mtime >= 0).then(|| {
            (stat.st_mtime as i128 * 1_000 + stat.st_mtime_nsec as i128 / 1_000_000) as i64
        });
        Ok(Some(WorkspaceFdMetadata {
            is_symlink,
            is_dir,
            is_file,
            len: stat.st_size.max(0) as u64,
            modified_at_ms,
        }))
    }
    #[cfg(not(unix))]
    {
        let _ = (directory, name);
        Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
    }
}

pub fn link_entry_at(directory: &File, old_name: &CStr, new_name: &CStr) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        let result = unsafe {
            libc::linkat(
                directory.as_raw_fd(),
                old_name.as_ptr(),
                directory.as_raw_fd(),
                new_name.as_ptr(),
                0,
            )
        };
        if result == 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (directory, old_name, new_name);
        Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
    }
}

pub fn rename_entry_at(directory: &File, old_name: &CStr, new_name: &CStr) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        let result = unsafe {
            libc::renameat(
                directory.as_raw_fd(),
                old_name.as_ptr(),
                directory.as_raw_fd(),
                new_name.as_ptr(),
            )
        };
        if result == 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (directory, old_name, new_name);
        Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
    }
}

pub fn unlink_entry_at(directory: &File, name: &CStr, is_dir: bool) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        let result = unsafe {
            libc::unlinkat(
                directory.as_raw_fd(),
                name.as_ptr(),
                if is_dir { libc::AT_REMOVEDIR } else { 0 },
            )
        };
        if result == 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (directory, name, is_dir);
        Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
    }
}

pub fn mkdir_at(directory: &File, name: &CStr) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        let result = unsafe { libc::mkdirat(directory.as_raw_fd(), name.as_ptr(), 0o700) };
        if result == 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (directory, name);
        Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
    }
}

/// List a directory opened by fd; names and metadata come from that same directory.
pub fn list_directory_fd(directory: &File) -> std::io::Result<(Vec<WorkspaceEntry>, bool)> {
    #[cfg(unix)]
    {
        use std::os::unix::io::IntoRawFd as _;
        // dup shares the directory offset, so repeated listings could appear empty.
        // openat(".") creates an independent stream anchored to this verified fd.
        let dot = CString::new(".").expect("a dot path has no NUL");
        let reader = openat_file(directory, &dot, libc::O_RDONLY | libc::O_DIRECTORY, 0)?;
        let stream = unsafe { libc::fdopendir(reader.into_raw_fd()) };
        if stream.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let mut entries = Vec::new();
        let mut truncated = false;
        let mut name_bytes = 0usize;
        loop {
            let raw = unsafe { libc::readdir(stream) };
            if raw.is_null() {
                break;
            }
            let name_bytes_raw = unsafe { CStr::from_ptr((*raw).d_name.as_ptr()) }.to_bytes();
            if name_bytes_raw == b"." || name_bytes_raw == b".." {
                continue;
            }
            let Some(name) = std::str::from_utf8(name_bytes_raw).ok().map(str::to_owned) else {
                continue;
            };
            if entries.len() >= MAX_LISTING_ENTRIES
                || name_bytes.saturating_add(name.len()) > MAX_LISTING_NAME_BYTES
            {
                truncated = true;
                break;
            }
            let Ok(c_name) = CString::new(name.as_bytes()) else {
                continue;
            };
            let Some(metadata) = entry_metadata_at(directory, &c_name)? else {
                continue;
            };
            name_bytes += name.len();
            let kind = if metadata.is_symlink {
                "symlink"
            } else if metadata.is_dir {
                "dir"
            } else {
                "file"
            };
            entries.push(WorkspaceEntry {
                name,
                kind,
                bytes: if metadata.is_dir { 0 } else { metadata.len },
                modified_at_ms: metadata.modified_at_ms,
            });
        }
        unsafe { libc::closedir(stream) };
        entries.sort_by(|left, right| left.name.cmp(&right.name));
        Ok((entries, truncated))
    }
    #[cfg(not(unix))]
    {
        let _ = directory;
        Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
    }
}

/// Delete one entry. A symlink is removed as a link; its target is untouched.
pub fn delete_entry(path: &Path) -> std::io::Result<()> {
    let (parent, name) = open_absolute_parent(path)?;
    let mut removed = 0usize;
    delete_entry_at(&parent, &name, 0, &mut removed)
}

fn open_absolute_parent(path: &Path) -> std::io::Result<(File, CString)> {
    if !path.is_absolute() {
        return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput));
    }
    let mut components = Vec::new();
    for component in path.components() {
        match component {
            Component::RootDir => {}
            Component::Normal(name) => {
                #[cfg(unix)]
                {
                    use std::os::unix::ffi::OsStrExt as _;
                    components.push(
                        CString::new(name.as_bytes())
                            .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))?,
                    );
                }
                #[cfg(not(unix))]
                {
                    components.push(
                        CString::new(name.to_string_lossy().as_bytes())
                            .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))?,
                    );
                }
            }
            Component::CurDir => {}
            Component::ParentDir | Component::Prefix(_) => {
                return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput));
            }
        }
    }
    let (name, parents) = components
        .split_last()
        .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
    let mut directory = open_root_directory(Path::new("/"))?;
    for component in parents {
        directory = open_directory_at(&directory, component)?;
    }
    Ok((directory, name.clone()))
}

fn delete_entry_at(
    parent: &File,
    name: &CStr,
    depth: usize,
    removed: &mut usize,
) -> std::io::Result<()> {
    if depth > 128 || *removed > 100_000 {
        return Err(std::io::Error::from(std::io::ErrorKind::Other));
    }
    let Some(metadata) = entry_metadata_at(parent, name)? else {
        return Ok(());
    };
    if metadata.is_dir && !metadata.is_symlink {
        let directory = match open_directory_at(parent, name) {
            Ok(directory) => directory,
            Err(error) => {
                // If the entry changed into a symlink, unlink the link itself.
                if entry_metadata_at(parent, name)?.is_some_and(|current| current.is_symlink) {
                    *removed = removed.saturating_add(1);
                    return unlink_entry_at(parent, name, false);
                }
                return Err(error);
            }
        };
        loop {
            let (entries, _) = list_directory_fd(&directory)?;
            if entries.is_empty() {
                break;
            }
            for entry in entries {
                let child = CString::new(entry.name.as_bytes())
                    .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
                delete_entry_at(&directory, &child, depth + 1, removed)?;
            }
        }
        *removed = removed.saturating_add(1);
        match unlink_entry_at(parent, name, true) {
            Ok(()) => Ok(()),
            Err(_error)
                if entry_metadata_at(parent, name)?.is_some_and(|current| current.is_symlink) =>
            {
                unlink_entry_at(parent, name, false)
            }
            Err(error) => Err(error),
        }
    } else {
        *removed = removed.saturating_add(1);
        unlink_entry_at(parent, name, false)
    }
}

/// At most 500 entries and 8 MiB of names per response.
pub const MAX_LISTING_ENTRIES: usize = 500;
pub const MAX_LISTING_NAME_BYTES: usize = 8 * 1024 * 1024;

/// List one directory without following symlinks. The directory itself and
/// all child metadata are obtained from opened descriptors.
pub fn list_directory(path: &Path) -> std::io::Result<(Vec<WorkspaceEntry>, bool)> {
    let guard = WorkspacePaths::new(path.to_path_buf()).map_err(path_error_to_io)?;
    let directory = guard.open_directory("").map_err(path_error_to_io)?;
    list_directory_fd(&directory)
}

fn path_error_to_io(error: PathError) -> std::io::Error {
    let kind = match error {
        PathError::NotFound => std::io::ErrorKind::NotFound,
        PathError::NotADirectory => std::io::ErrorKind::NotADirectory,
        PathError::Invalid => std::io::ErrorKind::InvalidInput,
    };
    std::io::Error::from(kind)
}

/// Apparent bytes under the workspace root, counted without resolving any
/// child path through the host namespace.
pub async fn directory_bytes(root: &Path) -> u64 {
    let Ok(guard) = WorkspacePaths::new(root.to_path_buf()) else {
        return 0;
    };
    let Ok(directory) = guard.open_directory("") else {
        return 0;
    };
    walk_bytes_fd(&directory).unwrap_or(0)
}

fn walk_bytes_fd(directory: &File) -> std::io::Result<u64> {
    use std::os::unix::io::IntoRawFd as _;
    let mut total = directory.metadata()?.len();
    let dot = CString::new(".").expect("a dot path has no NUL");
    let reader = openat_file(directory, &dot, libc::O_RDONLY | libc::O_DIRECTORY, 0)?;
    let stream = unsafe { libc::fdopendir(reader.into_raw_fd()) };
    if stream.is_null() {
        return Err(std::io::Error::last_os_error());
    }
    let result = (|| {
        loop {
            let raw = unsafe { libc::readdir(stream) };
            if raw.is_null() {
                break;
            }
            let name = unsafe { CStr::from_ptr((*raw).d_name.as_ptr()) };
            if matches!(name.to_bytes(), b"." | b"..") {
                continue;
            }
            let Some(metadata) = entry_metadata_at(directory, name)? else {
                continue;
            };
            if metadata.is_dir {
                if let Ok(child) = open_directory_at(directory, name) {
                    total = total.saturating_add(walk_bytes_fd(&child).unwrap_or(0));
                }
            } else {
                total = total.saturating_add(metadata.len);
            }
        }
        Ok(total)
    })();
    unsafe { libc::closedir(stream) };
    result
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
///
/// The workspace is guest-writable, so its `.git/config` is untrusted input:
/// git runs with a scrubbed environment (no server `GIT_*` variables), with
/// guest hooks, fsmonitor, pager and optional index locks disabled, so a
/// planted config cannot execute a host program while this runs.
pub async fn changed_paths(root: &Path, limit: usize) -> ChangedPaths {
    let mut command = tokio::process::Command::new("git");
    command
        .env_clear()
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_PAGER", "cat")
        .arg("--no-optional-locks")
        .arg("-c")
        .arg("core.fsmonitor=false")
        .arg("-c")
        .arg("core.hooksPath=/dev/null")
        .arg("-c")
        .arg("core.pager=cat")
        .arg("-C")
        .arg(root)
        .arg("status")
        .arg("--porcelain=v1")
        .arg("-z")
        .arg("--untracked-files=normal");
    if let Some(path) = std::env::var_os("PATH") {
        command.env("PATH", path);
    }
    let output = tokio::time::timeout(std::time::Duration::from_secs(10), command.output()).await;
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
/// missing or unreadable manifest returns `None`; names are validated and bounded here.
pub fn read_artifact_manifest(root: &Path, limit: usize) -> Option<Vec<String>> {
    let guard = WorkspacePaths::new(root.to_path_buf()).ok()?;
    let file = guard.open_file(".eggui/artifacts.json").ok()?;
    if file.metadata().ok()?.len() > 64 * 1024 {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(64 * 1024 + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() > 64 * 1024 {
        return None;
    }
    let raw = String::from_utf8(bytes).ok()?;
    let value: serde_json::Value = serde_json::from_str(&raw).ok()?;
    // The older shape wrote `{"artifacts":[...]}`; the current one writes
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
    let fail = |name: &str| StageError {
        name: name.to_owned(),
    };
    let guard = WorkspacePaths::new(root.to_path_buf()).map_err(|_| fail("inputs"))?;
    match guard.remove_entry("inputs") {
        Ok(()) => {}
        Err(PathError::NotFound) => {}
        Err(_) => return Err(fail("inputs")),
    }
    if inputs.is_empty() {
        return Ok(Vec::new());
    }
    let (parent, directory_name) = guard.open_parent("inputs").map_err(|_| fail("inputs"))?;
    mkdir_at(&parent, &directory_name).map_err(|_| fail("inputs"))?;
    let directory = guard.open_directory("inputs").map_err(|_| fail("inputs"))?;
    let mut used: Vec<String> = Vec::new();
    let mut guest_paths = Vec::new();
    for input in inputs {
        if input.bytes.len() > 16 * 1024 * 1024 {
            let _ = guard.remove_entry("inputs");
            return Err(fail(&input.name));
        }
        let name = unique_input_name(&sanitize_input_name(&input.name), &used);
        let file_name = CString::new(name.as_bytes()).map_err(|_| fail(&input.name))?;
        let mut file = match create_file_at(&directory, &file_name) {
            Ok(file) => file,
            Err(_) => {
                let _ = guard.remove_entry("inputs");
                return Err(fail(&input.name));
            }
        };
        use std::io::Write as _;
        if file.write_all(&input.bytes).is_err() || file.sync_all().is_err() {
            let _ = guard.remove_entry("inputs");
            return Err(fail(&input.name));
        }
        used.push(name.clone());
        guest_paths.push(format!("/workspace/inputs/{name}"));
    }
    let _ = directory.sync_all();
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
