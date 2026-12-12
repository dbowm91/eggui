//! Where the control plane lives: a per-host SQLite file or a shared
//! Postgres database.
//!
//! H011 makes the control plane an external hard dependency, but the control
//! database cannot hold the setting that names itself: the connection string
//! has to be read before the store is opened. So this configuration comes from
//! the environment, and the connection string itself from a private file that
//! never carries a password.
//!
//! The default is SQLite, because ADR-0046 decision 1 keeps a self-hosted
//! single-host installation running with one process and one file and no
//! Postgres. Postgres is an explicit opt-in, and a configuration that names it
//! without a readable connection string refuses to start rather than falling
//! back to SQLite: a silent fallback would put one installation's accounts in
//! two places, which is exactly the split-brain state the roadmap's invariants
//! forbid.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use crate::ControlError;

/// The backend that stores the control plane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlBackend {
    /// One SQLite file per host, the shipped single-host backend.
    Sqlite,
    /// One Postgres database shared by every node.
    Postgres,
}

impl ControlBackend {
    /// The value an operator reads in `doctor` and `readyz`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sqlite => "sqlite",
            Self::Postgres => "postgres",
        }
    }
}

/// Where the control plane is stored, and how a node reaches it.
///
/// The password is kept apart from the connection string on purpose: a DSN
/// file is a file an operator copies between hosts, and a password in it would
/// be a secret in every copy.
#[derive(Clone, PartialEq, Eq)]
pub struct ControlConfig {
    pub backend: ControlBackend,
    /// The Postgres connection string without a password; `None` for SQLite.
    pub dsn: Option<String>,
    /// The password for the DSN's user, supplied out of band.
    pub password: Option<String>,
    /// The directory holding the node-local control files: provider journals
    /// and their locks, which stay local even when the plane is shared.
    pub local_root: PathBuf,
}

impl ControlConfig {
    /// Names the backend. `sqlite` or `postgres`; absent means `sqlite`.
    pub const BACKEND_ENV: &'static str = "EGGUI_CONTROL_BACKEND";
    /// The connection string itself, for a container that has no config dir.
    pub const DSN_ENV: &'static str = "EGGUI_CONTROL_DSN";
    /// The path of the private file holding the connection string.
    pub const DSN_FILE_ENV: &'static str = "EGGUI_CONTROL_DSN_FILE";
    /// The password for the DSN's user, never written to a file.
    pub const PASSWORD_ENV: &'static str = "EGGUI_CONTROL_PASSWORD";
    /// The DSN file name used when `DSN_FILE_ENV` is absent.
    pub const DEFAULT_DSN_FILE: &'static str = "control.dsn";
    /// The optional private file that supplies backend and DSN together.
    pub const CONTROL_ENV_FILE: &'static str = "control.env";

    /// A single-host SQLite configuration rooted at a data directory.
    pub fn sqlite(local_root: impl Into<PathBuf>) -> Self {
        Self {
            backend: ControlBackend::Sqlite,
            dsn: None,
            password: None,
            local_root: local_root.into(),
        }
    }

    /// A Postgres configuration for one node.
    pub fn postgres(
        dsn: impl Into<String>,
        password: Option<String>,
        local_root: impl Into<PathBuf>,
    ) -> Self {
        Self {
            backend: ControlBackend::Postgres,
            dsn: Some(dsn.into()),
            password,
            local_root: local_root.into(),
        }
    }

    /// Resolve configuration when local and config files share one directory.
    pub fn resolve(local_root: &Path) -> Result<Self, ControlError> {
        Self::resolve_in(local_root, local_root)
    }

    /// Resolve configuration when local data and operator config are separate.
    pub fn resolve_in(local_root: &Path, config_dir: &Path) -> Result<Self, ControlError> {
        Self::resolve_with(local_root, config_dir, |key| std::env::var(key).ok())
    }

    /// Resolve the configuration from an injected lookup.
    ///
    /// The lookup is a parameter because a test must not write the process
    /// environment: the suite runs in parallel, and edition 2024 makes
    /// `set_var` unsafe for exactly this reason.
    pub fn resolve_with<F>(
        local_root: &Path,
        config_dir: &Path,
        lookup: F,
    ) -> Result<Self, ControlError>
    where
        F: Fn(&str) -> Option<String>,
    {
        let file_values = read_control_env_file(&config_dir.join(Self::CONTROL_ENV_FILE))?;
        let value = |key: &str| lookup(key).or_else(|| file_values.get(key).cloned());
        let backend = match value(Self::BACKEND_ENV).as_deref().map(str::trim) {
            None | Some("") | Some("sqlite") => ControlBackend::Sqlite,
            Some("postgres") => ControlBackend::Postgres,
            Some(other) => {
                return Err(ControlError(format!(
                    "control_backend_invalid: {other:?} is not a control backend; remedy: set {} to sqlite or postgres",
                    Self::BACKEND_ENV
                )));
            }
        };
        if backend == ControlBackend::Sqlite {
            // A node configured for SQLite ignores a stray DSN rather than
            // refusing: an image reused between roles is ordinary, and the
            // backend setting is the decision.
            return Ok(Self::sqlite(local_root));
        }
        let dsn = match value(Self::DSN_ENV)
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
        {
            Some(dsn) => dsn,
            None => {
                let path = lookup(Self::DSN_FILE_ENV)
                    .map(|value| PathBuf::from(value.trim()))
                    .unwrap_or_else(|| config_dir.join(Self::DEFAULT_DSN_FILE));
                read_dsn_file(&path)?
            }
        };
        if carries_password(&dsn) {
            return Err(ControlError(format!(
                "control_dsn_carries_password: {} must not carry a password; remedy: remove it from the connection string and set {} instead",
                if lookup(Self::DSN_ENV).is_some() {
                    Self::DSN_ENV
                } else {
                    "the DSN file"
                },
                Self::PASSWORD_ENV
            )));
        }
        let password = lookup(Self::PASSWORD_ENV).filter(|value| !value.is_empty());
        Ok(Self::postgres(dsn, password, local_root))
    }
}

impl std::fmt::Debug for ControlConfig {
    /// Redact the password: a debug line reaches a log, and a log is not where
    /// a secret belongs.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ControlConfig")
            .field("backend", &self.backend)
            .field("dsn", &self.dsn)
            .field("password", &self.password.as_ref().map(|_| "<redacted>"))
            .field("local_root", &self.local_root)
            .finish()
    }
}

/// Read optional backend and DSN values from the private operator file.
fn read_control_env_file(path: &Path) -> Result<BTreeMap<String, String>, ControlError> {
    let metadata = match std::fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(BTreeMap::new());
        }
        Err(error) => {
            return Err(ControlError(format!(
                "control_env_unreadable: cannot read {}: {error}",
                path.display()
            )));
        }
    };
    if !metadata.is_file() {
        return Err(ControlError(format!(
            "control_env_unreadable: {} is not a file",
            path.display()
        )));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = metadata.permissions().mode() & 0o777;
        if mode & 0o044 != 0 {
            return Err(ControlError(format!(
                "control_env_permissions: {} is mode {mode:04o} and must not be readable by group or world; remedy: chmod 600 {}",
                path.display(),
                path.display()
            )));
        }
    }
    let contents = std::fs::read_to_string(path).map_err(|error| {
        ControlError(format!(
            "control_env_unreadable: cannot read {}: {error}",
            path.display()
        ))
    })?;
    let mut values = BTreeMap::new();
    for (line_number, line) in contents.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(ControlError(format!(
                "control_env_invalid: {} line {} must be KEY=value",
                path.display(),
                line_number + 1
            )));
        };
        let key = key.trim();
        if key != ControlConfig::BACKEND_ENV && key != ControlConfig::DSN_ENV {
            return Err(ControlError(format!(
                "control_env_unknown_key: {} contains unsupported key {key:?}",
                path.display()
            )));
        }
        if values
            .insert(key.to_owned(), value.trim().to_owned())
            .is_some()
        {
            return Err(ControlError(format!(
                "control_env_invalid: {} repeats key {key:?}",
                path.display()
            )));
        }
    }
    Ok(values)
}

/// Whether a connection string carries a password of its own.
///
/// Both spellings an operator might paste are refused: a URL with
/// user:secret@host, and a keyword string with password=.
fn carries_password(dsn: &str) -> bool {
    let authority = match dsn.find("://") {
        Some(scheme_end) => {
            let rest = &dsn[scheme_end + 3..];
            rest.split('/').next().unwrap_or("")
        }
        // A keyword string has no scheme; the whole value is the authority.
        None => dsn,
    };
    if authority
        .split_whitespace()
        .any(|pair| pair.starts_with("password="))
    {
        return true;
    }
    match authority.rsplit_once('@') {
        Some((userinfo, _host)) => userinfo.contains(':'),
        None => false,
    }
}

/// Read a connection string from a file only its owner can read.
fn read_dsn_file(path: &Path) -> Result<String, ControlError> {
    let metadata = std::fs::metadata(path).map_err(|error| {
        ControlError(format!(
            "control_dsn_unreadable: cannot read {}: {error}; remedy: write the Postgres connection string to it and chmod 600 it",
            path.display()
        ))
    })?;
    if !metadata.is_file() {
        return Err(ControlError(format!(
            "control_dsn_unreadable: {} is not a file; remedy: point {} at the file holding the connection string",
            path.display(),
            ControlConfig::DSN_FILE_ENV
        )));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = metadata.permissions().mode() & 0o777;
        if mode & 0o077 != 0 {
            return Err(ControlError(format!(
                "control_dsn_permissions: {} is mode {mode:04o} and must not be readable by another user; remedy: chmod 600 {}",
                path.display(),
                path.display()
            )));
        }
    }
    let raw = std::fs::read_to_string(path).map_err(|error| {
        ControlError(format!(
            "control_dsn_unreadable: cannot read {}: {error}",
            path.display()
        ))
    })?;
    let dsn = raw.trim().to_owned();
    if dsn.is_empty() {
        return Err(ControlError(format!(
            "control_dsn_unreadable: {} is empty; remedy: write the Postgres connection string to it",
            path.display()
        )));
    }
    Ok(dsn)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |key| {
            pairs
                .iter()
                .find(|(name, _)| *name == key)
                .map(|(_, value)| (*value).to_owned())
        }
    }

    #[test]
    fn a_default_install_is_sqlite() {
        let root = Path::new("/data");
        let config = ControlConfig::resolve_with(root, root, lookup(&[])).unwrap();
        assert_eq!(config.backend, ControlBackend::Sqlite);
        assert_eq!(config.dsn, None);
        assert_eq!(config.local_root, Path::new("/data"));
    }

    #[test]
    fn an_unknown_backend_is_refused_rather_than_guessed() {
        let error = ControlConfig::resolve_with(
            Path::new("/data"),
            Path::new("/data"),
            lookup(&[(ControlConfig::BACKEND_ENV, "postgresql")]),
        )
        .unwrap_err();
        assert!(error.to_string().contains("control_backend_invalid"));
    }

    #[test]
    fn postgres_without_a_readable_dsn_is_refused() {
        let error = ControlConfig::resolve_with(
            Path::new("/data"),
            Path::new("/nonexistent-config"),
            lookup(&[(ControlConfig::BACKEND_ENV, "postgres")]),
        )
        .unwrap_err();
        assert!(error.to_string().contains("control_dsn_unreadable"));
    }

    #[test]
    fn a_dsn_with_a_password_is_refused() {
        let error = ControlConfig::resolve_with(
            Path::new("/data"),
            Path::new("/data"),
            lookup(&[
                (ControlConfig::BACKEND_ENV, "postgres"),
                (
                    ControlConfig::DSN_ENV,
                    "postgres://eggui:hunter2@localhost/eggui",
                ),
            ]),
        )
        .unwrap_err();
        assert!(error.to_string().contains("control_dsn_carries_password"));

        let keyword = ControlConfig::resolve_with(
            Path::new("/data"),
            Path::new("/data"),
            lookup(&[
                (ControlConfig::BACKEND_ENV, "postgres"),
                (
                    ControlConfig::DSN_ENV,
                    "host=localhost dbname=eggui password=hunter2",
                ),
            ]),
        )
        .unwrap_err();
        assert!(keyword.to_string().contains("control_dsn_carries_password"));
    }

    #[test]
    fn a_password_is_read_from_the_environment_and_never_debug_printed() {
        let config = ControlConfig::resolve_with(
            Path::new("/data"),
            Path::new("/data"),
            lookup(&[
                (ControlConfig::BACKEND_ENV, "postgres"),
                (ControlConfig::DSN_ENV, "postgres://eggui@localhost/eggui"),
                (ControlConfig::PASSWORD_ENV, "hunter2"),
            ]),
        )
        .unwrap();
        assert_eq!(config.backend, ControlBackend::Postgres);
        assert_eq!(config.password.as_deref(), Some("hunter2"));
        let debug = format!("{config:?}");
        assert!(!debug.contains("hunter2"), "{debug}");
        assert!(debug.contains("redacted"));
    }

    #[test]
    fn a_dsn_file_is_read_when_it_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("control.dsn");
        std::fs::write(&path, "  postgres://eggui@localhost/eggui\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let config = ControlConfig::resolve_with(
            directory.path(),
            directory.path(),
            lookup(&[(ControlConfig::BACKEND_ENV, "postgres")]),
        )
        .unwrap();
        assert_eq!(
            config.dsn.as_deref(),
            Some("postgres://eggui@localhost/eggui")
        );
    }

    #[test]
    fn a_dsn_file_readable_by_others_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("control.dsn");
        std::fs::write(&path, "postgres://eggui@localhost/eggui\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let error = ControlConfig::resolve_with(
            directory.path(),
            directory.path(),
            lookup(&[(ControlConfig::BACKEND_ENV, "postgres")]),
        )
        .unwrap_err();
        assert!(error.to_string().contains("control_dsn_permissions"));
    }

    #[test]
    fn an_empty_dsn_file_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("control.dsn");
        std::fs::write(&path, "   \n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let error = ControlConfig::resolve_with(
            directory.path(),
            directory.path(),
            lookup(&[(ControlConfig::BACKEND_ENV, "postgres")]),
        )
        .unwrap_err();
        assert!(error.to_string().contains("control_dsn_unreadable"));
    }

    #[cfg(unix)]
    #[test]
    fn control_env_file_supplies_backend_and_dsn() {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join(ControlConfig::CONTROL_ENV_FILE);
        std::fs::write(
            &path,
            "EGGUI_CONTROL_BACKEND=postgres\nEGGUI_CONTROL_DSN=postgres://eggui@localhost/control\n",
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let config =
            ControlConfig::resolve_with(directory.path(), directory.path(), lookup(&[])).unwrap();
        assert_eq!(config.backend, ControlBackend::Postgres);
        assert_eq!(
            config.dsn.as_deref(),
            Some("postgres://eggui@localhost/control")
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_group_readable_control_env_file_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join(ControlConfig::CONTROL_ENV_FILE);
        std::fs::write(&path, "EGGUI_CONTROL_BACKEND=postgres\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let error = ControlConfig::resolve_with(directory.path(), directory.path(), lookup(&[]))
            .unwrap_err();
        assert!(error.to_string().contains("control_env_permissions"));
    }

    #[cfg(unix)]
    #[test]
    fn environment_values_override_control_env_file_values() {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join(ControlConfig::CONTROL_ENV_FILE);
        std::fs::write(
            &path,
            "EGGUI_CONTROL_BACKEND=postgres\nEGGUI_CONTROL_DSN=postgres://eggui@localhost/file\n",
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let config = ControlConfig::resolve_with(
            directory.path(),
            directory.path(),
            lookup(&[(
                ControlConfig::DSN_ENV,
                "postgres://eggui@localhost/environment",
            )]),
        )
        .unwrap();
        assert_eq!(config.backend, ControlBackend::Postgres);
        assert_eq!(
            config.dsn.as_deref(),
            Some("postgres://eggui@localhost/environment")
        );
    }

    #[cfg(unix)]
    #[test]
    fn control_env_file_refuses_unknown_keys() {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join(ControlConfig::CONTROL_ENV_FILE);
        std::fs::write(&path, "EGGUI_CONTROL_PASSWORD=not-allowed\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let error = ControlConfig::resolve_with(directory.path(), directory.path(), lookup(&[]))
            .unwrap_err();
        assert!(error.to_string().contains("control_env_unknown_key"));
    }
}
