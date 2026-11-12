import Foundation

/// Stable, documented failure codes.
///
/// The raw values are part of the helper contract consumed by the Rust runtime
/// manager. Never rename or renumber a case; add new cases instead. Exit codes
/// are conventional and distinct per category. Guest process exit codes are
/// passed through unchanged and never collide with these because a guest exit
/// code is the caller's own result, not a helper category.
public enum RuntimeErrorCode: String, Sendable, CaseIterable {
    /// Invalid command line. Exit 64 (EX_USAGE).
    case usage = "runtime_usage"
    /// A host path failed validation (symlink, `..`, relative, not a directory).
    case pathRejected = "runtime_path_rejected"
    /// A pinned image or artifact digest did not match.
    case digestMismatch = "runtime_digest_mismatch"
    /// The image could not be pulled or loaded.
    case imagePullFailed = "runtime_image_pull_failed"
    /// The image was pulled but its rootfs could not be unpacked.
    case imageUnpackFailed = "runtime_image_unpack_failed"
    /// The persistent home image could not be created, validated or left intact.
    case homeFailed = "runtime_home_failed"
    /// A host mount or guest mount setup failed.
    case mountFailed = "runtime_mount_failed"
    /// The VM failed to create or boot.
    case bootFailed = "runtime_boot_failed"
    /// A non-specific runtime failure after the guest started.
    case runtimeFailed = "runtime_failed"
    /// A runtime manifest was malformed or failed validation.
    case manifestInvalid = "runtime_manifest_invalid"
    /// The host is not Apple silicon / macOS 26 / virtualization-capable.
    case unsupportedHost = "runtime_unsupported_host"
    /// The helper binary lacks `com.apple.security.virtualization`.
    case entitlementMissing = "runtime_entitlement_missing"

    /// Process exit code for this failure category.
    public var exitCode: Int32 {
        switch self {
        case .usage: return 64
        case .pathRejected: return 65
        case .digestMismatch: return 66
        case .imagePullFailed: return 67
        case .imageUnpackFailed: return 68
        case .homeFailed: return 69
        case .mountFailed: return 70
        case .bootFailed: return 71
        case .runtimeFailed: return 72
        case .manifestInvalid: return 73
        case .unsupportedHost: return 74
        case .entitlementMissing: return 75
        }
    }

    /// Whether this code means the runtime (not the guest) failed.
    public var isRuntimeFailure: Bool { true }
}

/// A helper failure with a stable code and a human-readable message.
///
/// Messages may contain host paths for operator debugging. They must never
/// contain secrets, and the Rust API must not forward them verbatim.
public struct RuntimeFailure: Error, Sendable, Equatable, CustomStringConvertible {
    public let code: RuntimeErrorCode
    public let message: String

    public init(_ code: RuntimeErrorCode, _ message: String) {
        self.code = code
        self.message = message
    }

    public var description: String { "\(code.rawValue): \(message)" }
}

/// Maps low-level errors into stable categories without hiding the cause.
public enum FailureClassifier {
    /// Classify a `LinuxContainer.create()` failure.
    ///
    /// Mount problems surface from the guest agent as arbitrary
    /// `ContainerizationError` messages, so the message is the only signal
    /// available. Boot failures remain the default.
    public static func classifyCreateFailure(_ error: Error) -> RuntimeErrorCode {
        let text = String(describing: error).lowercased()
        let mountWords = ["mount", "virtiofs", "ext4", "overlay", "no such file or directory: /run/container"]
        if mountWords.contains(where: { text.contains($0) }) {
            return .mountFailed
        }
        return .bootFailed
    }
}
