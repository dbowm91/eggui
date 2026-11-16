import Foundation

/// Filesystem layout inside the caller-supplied image store.
///
/// The store root itself belongs to `ImageStore` (OCI content, `state.json`).
/// Everything the helper owns lives under `eggui/`, so a store can be shared
/// with another tool without name collisions.
public struct RuntimeLayout: Sendable {
    public let storeRoot: String

    public init(storeRoot: String) {
        self.storeRoot = storeRoot
    }

    private static func join(_ base: String, _ component: String) -> String {
        (base as NSString).appendingPathComponent(component)
    }

    public var egguiRoot: String {
        Self.join(storeRoot, "eggui")
    }

    public var baseRoot: String {
        Self.join(egguiRoot, "base")
    }

    public var initfsRoot: String {
        Self.join(egguiRoot, "initfs")
    }

    public var workspacesRoot: String {
        Self.join(egguiRoot, "workspaces")
    }

    public var logsRoot: String {
        Self.join(egguiRoot, "logs")
    }

    public var locksRoot: String {
        Self.join(egguiRoot, "locks")
    }

    public func prepare() throws {
        for directory in [egguiRoot, baseRoot, initfsRoot, workspacesRoot, logsRoot, locksRoot] {
            do {
                try FileManager.default.createDirectory(
                    atPath: directory,
                    withIntermediateDirectories: true,
                    attributes: [.posixPermissions: 0o755]
                )
            } catch {
                throw RuntimeFailure(
                    .runtimeFailed,
                    "cannot create runtime directory \(directory): \(error.localizedDescription)"
                )
            }
        }
    }

    public func baseRootfsPath(imageDigest: String) -> String {
        Self.join(Self.join(baseRoot, Digest.token(imageDigest)), "rootfs.ext4")
    }

    public func initfsPath(initfsDigest: String) -> String {
        Self.join(Self.join(initfsRoot, Digest.token(initfsDigest)), "initfs.ext4")
    }

    /// The per-workspace copy of the base image.
    ///
    /// The pinned Containerization build strips `ro` from the rootfs before it
    /// becomes a disk attachment, so the base image is attached read-write and
    /// two VMs cannot share one file. The base is immutable, so each workspace
    /// gets an APFS clone: it shares blocks with the original and costs no
    /// measurable disk, while giving every VM its own file to attach.
    public func baseClonePath(workspaceKey: String, imageDigest: String) -> String {
        Self.join(
            Self.join(Self.join(workspacesRoot, workspaceKey), Digest.shortToken(imageDigest)),
            "base.ext4"
        )
    }

    public func writableLayerPath(workspaceKey: String, imageDigest: String) -> String {
        Self.join(
            Self.join(Self.join(workspacesRoot, workspaceKey), Digest.shortToken(imageDigest)),
            "writable.ext4"
        )
    }

    /// Proof that the writable layer was left after an orderly stop.
    ///
    /// The marker sits next to `writable.ext4` inside the workspace's own layer
    /// directory. It is never part of a mount, so the guest cannot see or
    /// modify it, and a corrupt guest filesystem cannot fake it.
    public func cleanStopMarkerPath(writableLayerPath: String) -> String {
        writableLayerPath + ".clean"
    }

    public func bootLogPath(workspaceKey: String) -> String {
        Self.join(logsRoot, "\(workspaceKey).boot.log")
    }

    public func lockPath(_ name: String) -> String {
        Self.join(locksRoot, "\(name).lock")
    }

    /// Stable, filesystem-safe key for a canonical workspace path.
    public func workspaceKey(canonicalWorkspace: String) -> String {
        String(Digest.sha256Hex(Data(canonicalWorkspace.utf8)).prefix(32))
    }

    public func containerID(workspaceKey: String) -> String {
        "eggui-" + String(workspaceKey.prefix(16))
    }
}
