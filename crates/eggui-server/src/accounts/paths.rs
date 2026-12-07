//! Hosting H002: the per-account data root and every path inside it.
//!
//! One account owns one directory. `AccountPaths` is the only way a handler
//! reaches a file, so the account boundary is a directory boundary and not an
//! `account_id` predicate on every table.

use std::path::{Component, Path, PathBuf};

/// A refusal from the account path layer. The message never carries a
/// credential and never carries the content of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountError(pub String);

impl std::fmt::Display for AccountError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

impl std::error::Error for AccountError {}

/// The account id is a directory name. It stays a plain token so a crafted id
/// can never reach outside the accounts directory.
const MAX_ACCOUNT_ID_LEN: usize = 64;

/// Every path an account may read or write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountPaths {
    root: PathBuf,
}

impl AccountPaths {
    /// Build the paths for one account under `<data_dir>/accounts/<id>`.
    pub fn new(data_dir: &Path, account_id: &str) -> Result<Self, AccountError> {
        if account_id.is_empty() || account_id.len() > MAX_ACCOUNT_ID_LEN {
            return Err(AccountError("Invalid account id.".into()));
        }
        if !account_id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '-')
        {
            return Err(AccountError("Invalid account id.".into()));
        }
        if account_id == "." || account_id == ".." {
            return Err(AccountError("Invalid account id.".into()));
        }
        Ok(Self {
            root: data_dir.join("accounts").join(account_id),
        })
    }

    /// The account root itself.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The content database. Its schema is the existing one, unchanged.
    pub fn database(&self) -> PathBuf {
        self.root.join("eggui.sqlite3")
    }

    /// The account's own provider file. It holds the account's BYO
    /// connections and nothing of anybody else's.
    pub fn providers_file(&self) -> PathBuf {
        self.root.join("providers.toml")
    }

    /// The plugin configuration.
    #[allow(dead_code)]
    pub fn plugins_file(&self) -> PathBuf {
        self.root.join("plugins.toml")
    }

    /// The MCP client configuration.
    pub fn mcp_file(&self) -> PathBuf {
        self.root.join("mcp.toml")
    }

    /// Attachments and their extracted documents.
    pub fn attachments_dir(&self) -> PathBuf {
        self.root.join("attachments")
    }

    /// Coding workspaces and their VMs.
    pub fn coding_dir(&self) -> PathBuf {
        self.root.join("coding")
    }

    /// Library assets.
    pub fn library_dir(&self) -> PathBuf {
        self.root.join("library")
    }

    /// The account's space (pages and files).
    pub fn space_dir(&self) -> PathBuf {
        self.root.join("space")
    }

    /// Exports.
    pub fn exports_dir(&self) -> PathBuf {
        self.root.join("exports")
    }

    /// The directories an account needs before it can serve anything.
    pub fn ensure(&self) -> Result<(), AccountError> {
        for directory in [
            self.root.clone(),
            self.attachments_dir(),
            self.coding_dir(),
            self.library_dir(),
            self.space_dir(),
            self.exports_dir(),
        ] {
            std::fs::create_dir_all(&directory).map_err(|error| {
                AccountError(format!("Cannot prepare an account directory: {error}"))
            })?;
            set_private_dir(&directory)?;
        }
        Ok(())
    }

    /// Resolve a relative path inside the account root.
    ///
    /// An absolute path, a parent traversal or a Windows prefix is refused
    /// before the path is joined, and the joined path is checked against the
    /// root afterwards. The check is lexical on purpose: it must hold even
    /// when the target does not exist yet.
    pub fn resolve_within(&self, relative: &str) -> Result<PathBuf, AccountError> {
        let candidate = Path::new(relative);
        if candidate.is_absolute() {
            return Err(AccountError("Invalid account path.".into()));
        }
        for component in candidate.components() {
            match component {
                Component::Normal(_) | Component::CurDir => {}
                _ => return Err(AccountError("Invalid account path.".into())),
            }
        }
        let joined = self.root.join(candidate);
        if !joined.starts_with(&self.root) {
            return Err(AccountError("Invalid account path.".into()));
        }
        Ok(joined)
    }

    /// Resolve a path that must already exist, and refuse it when it leaves
    /// the account root through a symbolic link.
    pub fn resolve_existing_within(&self, relative: &str) -> Result<PathBuf, AccountError> {
        let joined = self.resolve_within(relative)?;
        let root = std::fs::canonicalize(&self.root)
            .map_err(|_| AccountError("The account directory is not available.".into()))?;
        let target = std::fs::canonicalize(&joined)
            .map_err(|_| AccountError("That account file is not available.".into()))?;
        if !target.starts_with(&root) {
            return Err(AccountError("Invalid account path.".into()));
        }
        Ok(target)
    }
}

/// Create a directory only the owner may read.
fn set_private_dir(directory: &Path) -> Result<(), AccountError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let permissions = std::fs::Permissions::from_mode(0o700);
        std::fs::set_permissions(directory, permissions).map_err(|error| {
            AccountError(format!("Cannot secure an account directory: {error}"))
        })?;
    }
    #[cfg(not(unix))]
    let _ = directory;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths() -> (tempfile::TempDir, AccountPaths) {
        let directory = tempfile::tempdir().unwrap();
        let paths = AccountPaths::new(directory.path(), "acct-1").unwrap();
        (directory, paths)
    }

    #[test]
    fn the_root_is_the_account_directory_under_the_data_directory() {
        let (directory, paths) = paths();
        assert_eq!(
            paths.root(),
            directory.path().join("accounts").join("acct-1")
        );
        assert_eq!(paths.database(), paths.root().join("eggui.sqlite3"));
        assert!(paths.providers_file().starts_with(paths.root()));
        assert!(paths.attachments_dir().starts_with(paths.root()));
    }

    #[test]
    fn a_crafted_account_id_cannot_escape_the_accounts_directory() {
        let directory = tempfile::tempdir().unwrap();
        for id in ["", "..", "../other", "a/b", "a\\b", ".", "with space"] {
            assert!(
                AccountPaths::new(directory.path(), id).is_err(),
                "the id {id:?} must be refused"
            );
        }
        assert!(AccountPaths::new(directory.path(), "abc-123").is_ok());
    }

    #[test]
    fn a_parent_traversal_is_refused() {
        let (_directory, paths) = paths();
        assert!(paths.resolve_within("../other/secret").is_err());
        assert!(paths.resolve_within("nested/../../other").is_err());
        assert!(paths.resolve_within("/etc/passwd").is_err());
        assert!(paths.resolve_within("nested/file.txt").is_ok());
    }

    #[test]
    fn a_symbolic_link_out_of_the_account_root_is_refused() {
        let (_directory, paths) = paths();
        paths.ensure().unwrap();
        let outside = _directory.path().join("outside.txt");
        std::fs::write(&outside, "secret").unwrap();
        #[cfg(unix)]
        {
            let link = paths.root().join("link.txt");
            std::os::unix::fs::symlink(&outside, &link).unwrap();
            assert!(paths.resolve_existing_within("link.txt").is_err());
            assert!(paths.resolve_existing_within("attachments").is_ok());
        }
    }

    #[test]
    fn ensure_creates_the_directories_the_account_needs() {
        let (_directory, paths) = paths();
        paths.ensure().unwrap();
        for directory in [
            paths.attachments_dir(),
            paths.coding_dir(),
            paths.library_dir(),
            paths.space_dir(),
            paths.exports_dir(),
        ] {
            assert!(directory.is_dir(), "{directory:?} must exist");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(paths.root())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o700, "the account root stays private");
        }
    }
}
