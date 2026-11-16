import Foundation

/// Static build metadata reported by `eggui-vm version` and `eggui-vm probe`.
///
/// The Containerization revision is part of the public helper contract: the
/// Rust runtime manager records it in the manifest and refuses a mismatched
/// helper. Bump `helperVersion` only with a matching manifest.
public enum BuildInfo {
    /// Semantic version of this helper.
    public static let helperVersion = "0.1.1"

    /// Pinned Apple Containerization commit (see `Package.swift`).
    public static let containerizationCommit = "7723232d1832e059f2a092bc3377f844ec7b3803"

    /// Version of the runtime `manifest.json` format this helper understands.
    public static let manifestFormatVersion = 1

    /// Platform triple this helper was built for, e.g. `arm64-apple-macosx26.0`.
    public static let buildTarget: String = {
        #if arch(arm64)
        let arch = "arm64"
        #elseif arch(x86_64)
        let arch = "x86_64"
        #else
        let arch = "unknown"
        #endif
        #if os(macOS)
        let version = ProcessInfo.processInfo.operatingSystemVersion
        return "\(arch)-apple-macosx\(version.majorVersion).\(version.minorVersion)"
        #else
        return arch
        #endif
    }()

    /// Human-readable host OS version, e.g. `Version 26.6.2 (Build 25G... )`.
    public static var hostOSVersion: String {
        ProcessInfo.processInfo.operatingSystemVersionString
    }

    /// Host architecture as reported to the manager.
    public static var hostArchitecture: String {
        #if arch(arm64)
        return "arm64"
        #elseif arch(x86_64)
        return "x86_64"
        #else
        return "unknown"
        #endif
    }
}
