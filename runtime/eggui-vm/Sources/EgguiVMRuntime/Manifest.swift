import Foundation

/// A pinned runtime artifact (kernel or initfs) as recorded by the Rust
/// runtime manager in `versions/<version>/manifest.json`.
public struct ArtifactPin: Codable, Sendable, Equatable {
    public var url: String
    public var sha256: String
    public var size: Int64?
    public var license: String
    public var sourceURL: String

    public init(
        url: String,
        sha256: String,
        size: Int64? = nil,
        license: String,
        sourceURL: String
    ) {
        self.url = url
        self.sha256 = sha256
        self.size = size
        self.license = license
        self.sourceURL = sourceURL
    }

    enum CodingKeys: String, CodingKey {
        case url
        case sha256
        case size
        case license
        case sourceURL = "source_url"
    }
}

/// Optional build metadata recorded in a runtime manifest.
public struct BuildMetadata: Codable, Sendable, Equatable {
    public var createdAt: String?
    public var swiftVersion: String?
    public var target: String?

    public init(createdAt: String? = nil, swiftVersion: String? = nil, target: String? = nil) {
        self.createdAt = createdAt
        self.swiftVersion = swiftVersion
        self.target = target
    }

    enum CodingKeys: String, CodingKey {
        case createdAt = "created_at"
        case swiftVersion = "swift_version"
        case target
    }
}

/// The runtime manifest format shared with the Rust manager.
///
/// The helper validates a manifest before it is accepted; the manager owns
/// installation and rollback. Both sides use the same field names.
public struct RuntimeManifest: Codable, Sendable, Equatable {
    public var formatVersion: Int
    public var helperVersion: String
    public var containerizationCommit: String
    public var kernel: ArtifactPin
    public var initfs: ArtifactPin
    public var build: BuildMetadata?

    public init(
        formatVersion: Int,
        helperVersion: String,
        containerizationCommit: String,
        kernel: ArtifactPin,
        initfs: ArtifactPin,
        build: BuildMetadata? = nil
    ) {
        self.formatVersion = formatVersion
        self.helperVersion = helperVersion
        self.containerizationCommit = containerizationCommit
        self.kernel = kernel
        self.initfs = initfs
        self.build = build
    }

    enum CodingKeys: String, CodingKey {
        case formatVersion = "format_version"
        case helperVersion = "helper_version"
        case containerizationCommit = "containerization_commit"
        case kernel
        case initfs
        case build
    }
}

/// Manifest loading and validation.
public enum ManifestLoader {
    /// Load and validate a manifest from disk.
    public static func load(path: String) throws -> RuntimeManifest {
        let data: Data
        do {
            data = try Data(contentsOf: URL(fileURLWithPath: path))
        } catch {
            throw RuntimeFailure(.manifestInvalid, "manifest could not be read: \(error.localizedDescription)")
        }
        return try decode(data)
    }

    /// Decode and validate a manifest from JSON bytes.
    public static func decode(_ data: Data) throws -> RuntimeManifest {
        let manifest: RuntimeManifest
        do {
            manifest = try JSONDecoder().decode(RuntimeManifest.self, from: data)
        } catch {
            throw RuntimeFailure(.manifestInvalid, "manifest is not valid JSON: \(error.localizedDescription)")
        }
        try validate(manifest)
        return manifest
    }

    /// Validate a decoded manifest.
    public static func validate(_ manifest: RuntimeManifest) throws {
        guard manifest.formatVersion == BuildInfo.manifestFormatVersion else {
            throw RuntimeFailure(
                .manifestInvalid,
                "unsupported format_version \(manifest.formatVersion); expected \(BuildInfo.manifestFormatVersion)"
            )
        }
        guard isVersion(manifest.helperVersion) else {
            throw RuntimeFailure(.manifestInvalid, "helper_version is not a semantic version")
        }
        guard isCommit(manifest.containerizationCommit) else {
            throw RuntimeFailure(.manifestInvalid, "containerization_commit is not a 40-character hex revision")
        }
        try validatePin(manifest.kernel, name: "kernel")
        try validatePin(manifest.initfs, name: "initfs")
        if let build = manifest.build {
            if let target = build.target, target.isEmpty {
                throw RuntimeFailure(.manifestInvalid, "build.target must not be empty")
            }
        }
    }

    /// Validate a pinned artifact entry.
    public static func validatePin(_ pin: ArtifactPin, name: String) throws {
        guard isHTTPS(pin.url) else {
            throw RuntimeFailure(.manifestInvalid, "\(name).url must be an https URL")
        }
        guard Digest.normalized(pin.sha256) != nil else {
            throw RuntimeFailure(.manifestInvalid, "\(name).sha256 must be sha256:<64 hex characters>")
        }
        if let size = pin.size, size <= 0 {
            throw RuntimeFailure(.manifestInvalid, "\(name).size must be positive when present")
        }
        guard !pin.license.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw RuntimeFailure(.manifestInvalid, "\(name).license must not be empty")
        }
        guard isHTTPS(pin.sourceURL) else {
            throw RuntimeFailure(.manifestInvalid, "\(name).source_url must be an https URL")
        }
    }

    private static func isHTTPS(_ value: String) -> Bool {
        guard let url = URL(string: value), url.scheme == "https", url.host != nil else {
            return false
        }
        return true
    }

    private static func isVersion(_ value: String) -> Bool {
        let pattern = #"^[0-9]+\.[0-9]+\.[0-9]+([-+][0-9A-Za-z.-]+)?$"#
        return value.range(of: pattern, options: .regularExpression) != nil
    }

    private static func isCommit(_ value: String) -> Bool {
        value.count == 40 && value.allSatisfy { character in
            character.isNumber || ("a"..."f").contains(String(character))
        }
    }
}
