import Darwin
import Foundation

/// Host path validation and canonicalization.
///
/// The helper canonicalizes every host path once, before any VM or mount is
/// created. The canonical path is what is handed to virtiofs, so a later
/// symlink swap cannot change what was mounted.
///
/// Rules:
/// * the path must be absolute;
/// * `.` and `..` components are rejected outright;
/// * the final component must not be a symbolic link;
/// * workspace and seed sources must be existing directories;
/// * the home image may be missing (it is created) but its parent must exist;
/// * `/` and the user's home directory are never accepted as a workspace.
public enum PathGuard {
    /// Validate a path that must already be a directory.
    ///
    /// The final component is checked with `lstat`, so a symlink is rejected
    /// even though intermediate components (for example macOS `/tmp` ->
    /// `/private/tmp`) are resolved by `realpath`.
    public static func canonicalDirectory(_ raw: String, role: String) throws -> String {
        try rejectUnsafeSyntax(raw, role: role)
        guard let mode = lstatMode(raw) else {
            throw RuntimeFailure(.pathRejected, "\(role) does not exist")
        }
        guard (mode & S_IFMT) == S_IFLNK else {
            guard (mode & S_IFMT) == S_IFDIR else {
                throw RuntimeFailure(.pathRejected, "\(role) is not a directory")
            }
            let canonical = try resolve(raw, role: role)
            try rejectDangerousDirectory(canonical, role: role)
            return canonical
        }
        throw RuntimeFailure(.pathRejected, "\(role) must not be a symbolic link")
    }

    /// Validate a path that may be created later (the home ext4 image).
    ///
    /// The parent must exist and be a real directory. An existing final file
    /// must be a regular file and must not be a symlink.
    public static func canonicalFileForCreation(_ raw: String, role: String) throws -> String {
        try rejectUnsafeSyntax(raw, role: role)
        let parent = (raw as NSString).deletingLastPathComponent
        let name = (raw as NSString).lastPathComponent
        guard !name.isEmpty, name != ".", name != ".." else {
            throw RuntimeFailure(.pathRejected, "\(role) has no file name")
        }
        let canonicalParent = try canonicalExistingDirectory(parent, role: "\(role) parent")
        let final = canonicalParent == "/" ? "/\(name)" : "\(canonicalParent)/\(name)"
        if let mode = lstatMode(final) {
            guard (mode & S_IFMT) != S_IFLNK else {
                throw RuntimeFailure(.pathRejected, "\(role) must not be a symbolic link")
            }
            guard (mode & S_IFMT) == S_IFREG else {
                throw RuntimeFailure(.pathRejected, "\(role) must be a regular file")
            }
        }
        return final
    }

    /// Validate an existing readable regular file, following a final symlink.
    ///
    /// Kernel and initfs artifacts may be selected through a `current/kernel`
    /// style symlink in a versioned runtime directory, so symlinks are
    /// resolved rather than rejected for these inputs.
    public static func canonicalReadableFile(_ raw: String, role: String) throws -> String {
        try rejectUnsafeSyntax(raw, role: role)
        var info = stat()
        guard stat(raw, &info) == 0 else {
            throw RuntimeFailure(.pathRejected, "\(role) does not exist")
        }
        guard (info.st_mode & S_IFMT) == S_IFREG else {
            throw RuntimeFailure(.pathRejected, "\(role) is not a regular file")
        }
        guard info.st_size > 0 else {
            throw RuntimeFailure(.pathRejected, "\(role) is empty")
        }
        return try resolve(raw, role: role)
    }

    /// Validate or create an image-store style directory. Final symlinks are
    /// allowed here (a data directory may legitimately be a symlink) and are
    /// resolved to the real path.
    public static func prepareDirectory(_ raw: String, role: String) throws -> String {
        try rejectUnsafeSyntax(raw, role: role)
        if let mode = lstatMode(raw) {
            guard (mode & S_IFMT) != S_IFLNK else {
                return try canonicalDirectoryFollowingFinalSymlink(raw, role: role)
            }
            guard (mode & S_IFMT) == S_IFDIR else {
                throw RuntimeFailure(.pathRejected, "\(role) is not a directory")
            }
            return try resolve(raw, role: role)
        }
        let parent = (raw as NSString).deletingLastPathComponent
        let name = (raw as NSString).lastPathComponent
        guard !name.isEmpty, name != ".", name != ".." else {
            throw RuntimeFailure(.pathRejected, "\(role) has no directory name")
        }
        let canonicalParent = try canonicalExistingDirectory(parent, role: "\(role) parent")
        let final = canonicalParent == "/" ? "/\(name)" : "\(canonicalParent)/\(name)"
        do {
            try FileManager.default.createDirectory(
                atPath: final,
                withIntermediateDirectories: false,
                attributes: [.posixPermissions: 0o755]
            )
        } catch {
            if lstatMode(final) == nil {
                throw RuntimeFailure(.pathRejected, "\(role) could not be created: \(error.localizedDescription)")
            }
        }
        return try resolve(final, role: role)
    }

    /// Require that a host path is absolute and has no `.`/`..` component.
    public static func rejectUnsafeSyntax(_ raw: String, role: String) throws {
        guard !raw.isEmpty, raw.count <= 4096 else {
            throw RuntimeFailure(.pathRejected, "\(role) is empty or too long")
        }
        guard !raw.contains("\0") else {
            throw RuntimeFailure(.pathRejected, "\(role) contains a NUL byte")
        }
        guard raw.hasPrefix("/") else {
            throw RuntimeFailure(.pathRejected, "\(role) must be an absolute host path")
        }
        let components = raw.split(separator: "/", omittingEmptySubsequences: true)
        for component in components where component == "." || component == ".." {
            throw RuntimeFailure(.pathRejected, "\(role) must not contain '..' or '.' components")
        }
    }

    /// Reject `/` and the current user's home directory as a workspace/seed.
    public static func rejectDangerousDirectory(_ canonical: String, role: String) throws {
        if canonical == "/" {
            throw RuntimeFailure(.pathRejected, "\(role) must not be the host root")
        }
        if let home = try? resolve(FileManager.default.homeDirectoryForCurrentUser.path, role: "home") {
            if canonical == home {
                throw RuntimeFailure(.pathRejected, "\(role) must not be the user's home directory")
            }
        }
    }

    /// True when the path exists and is a directory (following symlinks).
    public static func isDirectory(_ raw: String) -> Bool {
        var info = stat()
        return stat(raw, &info) == 0 && (info.st_mode & S_IFMT) == S_IFDIR
    }

    /// True when the path exists and is a regular file (following symlinks).
    public static func isRegularFile(_ raw: String) -> Bool {
        var info = stat()
        return stat(raw, &info) == 0 && (info.st_mode & S_IFMT) == S_IFREG
    }

    /// True when the final path component is a symbolic link.
    public static func isSymbolicLink(_ raw: String) -> Bool {
        guard let mode = lstatMode(raw) else { return false }
        return (mode & S_IFMT) == S_IFLNK
    }

    /// Size in bytes, or nil when the file is absent.
    public static func fileSize(_ raw: String) -> Int64? {
        var info = stat()
        guard stat(raw, &info) == 0, (info.st_mode & S_IFMT) == S_IFREG else { return nil }
        return info.st_size
    }

    // MARK: - Internals

    private static func canonicalExistingDirectory(_ raw: String, role: String) throws -> String {
        var info = stat()
        guard stat(raw, &info) == 0 else {
            throw RuntimeFailure(.pathRejected, "\(role) does not exist")
        }
        guard (info.st_mode & S_IFMT) == S_IFDIR else {
            throw RuntimeFailure(.pathRejected, "\(role) is not a directory")
        }
        return try resolve(raw, role: role)
    }

    private static func canonicalDirectoryFollowingFinalSymlink(_ raw: String, role: String) throws -> String {
        let canonical = try resolve(raw, role: role)
        guard isDirectory(canonical) else {
            throw RuntimeFailure(.pathRejected, "\(role) is not a directory")
        }
        return canonical
    }

    private static func lstatMode(_ raw: String) -> mode_t? {
        var info = stat()
        guard lstat(raw, &info) == 0 else { return nil }
        return info.st_mode
    }

    private static func resolve(_ raw: String, role: String) throws -> String {
        guard let pointer = realpath(raw, nil) else {
            throw RuntimeFailure(
                .pathRejected,
                "\(role) cannot be resolved (errno \(errno))"
            )
        }
        defer { free(pointer) }
        return String(cString: pointer)
    }
}
