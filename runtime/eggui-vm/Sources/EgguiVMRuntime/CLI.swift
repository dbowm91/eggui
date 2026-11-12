import Foundation

/// Network attachment requested for the VM.
public enum NetworkMode: String, Sendable, Equatable, CaseIterable {
    /// Outbound-only Virtualization.framework NAT (no vmnet, no inbound).
    case nat
    /// No network interface at all.
    case none
}

/// A Linux user to run the guest process as.
///
/// `--user` accepts either a Linux user name (`agent`) or a numeric
/// `uid[:gid]` (`1000`). Names are resolved inside the image by the guest
/// runtime. Numeric IDs are used verbatim.
public struct UserSpec: Sendable, Equatable {
    public let raw: String
    /// Set when `raw` is a name.
    public let name: String?
    /// Set when `raw` is numeric.
    public let numericUID: UInt32?
    /// Set when `raw` is `uid:gid`.
    public let numericGID: UInt32?

    public init(raw: String, name: String?, numericUID: UInt32?, numericGID: UInt32?) {
        self.raw = raw
        self.name = name
        self.numericUID = numericUID
        self.numericGID = numericGID
    }

    /// The string handed to the guest user resolver.
    public var guestUserString: String { raw }

    /// Destination of the persistent home block.
    ///
    /// Root keeps the documented default `/home/agent`; a named user gets
    /// `/home/<name>`. Numeric users keep `/home/agent` because the helper
    /// cannot know the image's name for that uid without booting.
    public var guestHome: String {
        guard let name, name != "root" else { return "/home/agent" }
        return "/home/\(name)"
    }

    /// Numeric ownership to apply to a freshly formatted home filesystem.
    public var numericIdentity: (uid: UInt32, gid: UInt32)? {
        guard let numericUID else { return nil }
        return (numericUID, numericGID ?? numericUID)
    }

    public static func parse(_ raw: String) throws -> UserSpec {
        let value = raw.trimmingCharacters(in: .whitespaces)
        guard !value.isEmpty, value.count <= 64 else {
            throw RuntimeFailure(.usage, "invalid --user '\(raw)'")
        }
        if value.contains(":") {
            let parts = value.split(separator: ":", omittingEmptySubsequences: false)
            guard parts.count == 2,
                let uid = UInt32(parts[0]),
                let gid = UInt32(parts[1])
            else {
                throw RuntimeFailure(.usage, "invalid --user '\(raw)': expected uid:gid")
            }
            return UserSpec(raw: value, name: nil, numericUID: uid, numericGID: gid)
        }
        if value.allSatisfy({ $0.isNumber }) {
            guard let uid = UInt32(value) else {
                throw RuntimeFailure(.usage, "invalid --user '\(raw)': uid out of range")
            }
            return UserSpec(raw: value, name: nil, numericUID: uid, numericGID: nil)
        }
        let first = value.unicodeScalars.first!
        let firstOK = CharacterSet.letters.union(CharacterSet(charactersIn: "_")).contains(first)
        let restOK = value.unicodeScalars.dropFirst().allSatisfy {
            CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "_-")).contains($0)
        }
        guard firstOK, restOK else {
            throw RuntimeFailure(.usage, "invalid --user '\(raw)': not a Linux user name or uid")
        }
        return UserSpec(raw: value, name: value, numericUID: nil, numericGID: nil)
    }
}

/// Options for `eggui-vm probe`.
public struct ProbeOptions: Sendable, Equatable {
    public var json: Bool = false
    public var kernel: String?
    public var initfs: String?
    public var imageStore: String?
    public var manifest: String?

    public init(
        json: Bool = false,
        kernel: String? = nil,
        initfs: String? = nil,
        imageStore: String? = nil,
        manifest: String? = nil
    ) {
        self.json = json
        self.kernel = kernel
        self.initfs = initfs
        self.imageStore = imageStore
        self.manifest = manifest
    }
}

/// Fully parsed `eggui-vm run` invocation.
public struct RunOptions: Sendable, Equatable {
    public var image: String
    public var imageDigest: String?
    public var imageStore: String
    public var kernel: String
    public var initfs: String
    public var initfsDigest: String?
    public var workspace: String
    public var home: String
    public var homeSizeMB: Int = 2048
    public var seedDir: String?
    public var cpus: Int = 2
    public var memoryMB: Int = 2048
    public var rootfsSizeMB: Int = 4096
    public var network: NetworkMode = .nat
    public var user: String = "root"
    /// Guest environment entries from repeated `--env NAME=VALUE`.
    ///
    /// Empty means "the image default", which is the single `PATH` entry the
    /// process configuration supplies. Values are configuration, never secrets:
    /// argv is visible to `ps`.
    public var env: [EnvironmentEntry] = []
    public var command: [String] = []
    /// Grace period for SIGTERM/SIGINT/parent loss before force-stopping.
    public var graceSeconds: Double = 10
    /// Grace period after stdin EOF before force-stopping. A generous bound
    /// keeps one-shot commands working while guaranteeing no orphan VM.
    public var stdinEOFGraceSeconds: Double = 30
    /// Upper bound for the graceful `container.stop()` call.
    public var stopTimeoutSeconds: Double = 20
    /// Inherited read descriptor whose EOF means the parent died.
    ///
    /// The runtime manager creates a pipe, keeps the write end and passes the
    /// read end here. Without it the helper falls back to a kernel process
    /// source for the current parent.
    public var parentDeathFD: Int32?

    public init(
        image: String,
        imageDigest: String? = nil,
        imageStore: String,
        kernel: String,
        initfs: String,
        initfsDigest: String? = nil,
        workspace: String,
        home: String,
        homeSizeMB: Int = 2048,
        seedDir: String? = nil,
        cpus: Int = 2,
        memoryMB: Int = 2048,
        rootfsSizeMB: Int = 4096,
        network: NetworkMode = .nat,
        user: String = "root",
        env: [EnvironmentEntry] = [],
        command: [String],
        graceSeconds: Double = 10,
        stdinEOFGraceSeconds: Double = 30,
        stopTimeoutSeconds: Double = 20,
        parentDeathFD: Int32? = nil
    ) {
        self.image = image
        self.imageDigest = imageDigest
        self.imageStore = imageStore
        self.kernel = kernel
        self.initfs = initfs
        self.initfsDigest = initfsDigest
        self.workspace = workspace
        self.home = home
        self.homeSizeMB = homeSizeMB
        self.seedDir = seedDir
        self.cpus = cpus
        self.memoryMB = memoryMB
        self.rootfsSizeMB = rootfsSizeMB
        self.network = network
        self.user = user
        self.env = env
        self.command = command
        self.graceSeconds = graceSeconds
        self.stdinEOFGraceSeconds = stdinEOFGraceSeconds
        self.stopTimeoutSeconds = stopTimeoutSeconds
        self.parentDeathFD = parentDeathFD
    }

    public var userSpec: UserSpec {
        // Parsing is validated in `validate()`; this fallback is unreachable
        // for a parsed invocation and keeps callers non-optional.
        (try? UserSpec.parse(user)) ?? UserSpec(raw: "root", name: "root", numericUID: nil, numericGID: nil)
    }

    /// Cross-field validation that does not touch the filesystem.
    public func validate() throws {
        guard !image.isEmpty else { throw RuntimeFailure(.usage, "missing --image") }
        guard !imageStore.isEmpty else { throw RuntimeFailure(.usage, "missing --image-store") }
        guard !kernel.isEmpty else { throw RuntimeFailure(.usage, "missing --kernel") }
        guard !initfs.isEmpty else { throw RuntimeFailure(.usage, "missing --initfs") }
        guard !workspace.isEmpty else { throw RuntimeFailure(.usage, "missing --workspace") }
        guard !home.isEmpty else { throw RuntimeFailure(.usage, "missing --home") }
        guard !command.isEmpty else { throw RuntimeFailure(.usage, "missing guest command after --") }
        guard (1...64).contains(cpus) else {
            throw RuntimeFailure(.usage, "--cpus must be between 1 and 64")
        }
        guard (128...1_048_576).contains(memoryMB) else {
            throw RuntimeFailure(.usage, "--memory-mb must be between 128 and 1048576")
        }
        guard (64...1_048_576).contains(rootfsSizeMB) else {
            throw RuntimeFailure(.usage, "--rootfs-size-mb must be between 64 and 1048576")
        }
        guard (1...1_048_576).contains(homeSizeMB) else {
            throw RuntimeFailure(.usage, "--home-size-mb must be between 1 and 1048576")
        }
        guard graceSeconds >= 0, graceSeconds <= 3600 else {
            throw RuntimeFailure(.usage, "--grace-seconds must be between 0 and 3600")
        }
        guard stdinEOFGraceSeconds >= 0, stdinEOFGraceSeconds <= 3600 else {
            throw RuntimeFailure(.usage, "--stdin-eof-grace-seconds must be between 0 and 3600")
        }
        guard stopTimeoutSeconds > 0, stopTimeoutSeconds <= 3600 else {
            throw RuntimeFailure(.usage, "--stop-timeout-seconds must be between 1 and 3600")
        }
        if let parentDeathFD {
            guard parentDeathFD >= 0, parentDeathFD <= 1024 else {
                throw RuntimeFailure(.usage, "--parent-death-fd must be a non-negative descriptor")
            }
        }
        _ = try UserSpec.parse(user)
        try GuestEnvironment.validate(env)
        if let imageDigest, Digest.normalized(imageDigest) == nil {
            throw RuntimeFailure(.usage, "--image-digest must be sha256:<64 hex characters>")
        }
        if let initfsDigest, Digest.normalized(initfsDigest) == nil {
            throw RuntimeFailure(.usage, "--initfs-digest must be sha256:<64 hex characters>")
        }
    }
}

/// Parsed subcommand.
public enum CLICommand: Sendable, Equatable {
    case version(json: Bool)
    case probe(ProbeOptions)
    case run(RunOptions)
    case help
}

/// Hand-written argument parser.
///
/// `run` intentionally requires `--` before the guest command so a guest flag
/// can never be mistaken for a helper flag and so helper stdout stays clean.
public enum CLI {
    public static let helpText = """
        eggui-vm \(BuildInfo.helperVersion) — EggUI coding workspace VM helper

        USAGE
          eggui-vm version [--json]
          eggui-vm probe [--json] [--kernel <path>] [--initfs <path-or-reference>]
                         [--image-store <dir>] [--manifest <path>]
          eggui-vm run --image <oci-reference> --image-store <dir> --kernel <path>
                       --initfs <path-or-reference> --workspace <abs-dir> --home <abs-ext4>
                       [--home-size-mb <n>] [--seed-dir <dir>] [--cpus <n>]
                       [--memory-mb <n>] [--rootfs-size-mb <n>] [--network nat|none]
                       [--user <name|uid>] [--image-digest <sha256:...>]
                       [--initfs-digest <sha256:...>] [--grace-seconds <n>]
                       [--stdin-eof-grace-seconds <n>] [--stop-timeout-seconds <n>]
                       [--parent-death-fd <fd>] [--env NAME=VALUE]...
                       -- <command> [args...]

        INVARIANTS
          * stdout carries only the guest process's stdout bytes.
          * exactly one "eggui-vm: ready" line is written to stderr after start.
          * the only host paths exposed are the workspace, the home ext4 image,
            and an optional read-only seed directory.
          * no VM outlives the helper; SIGTERM/SIGINT/stdin EOF/parent loss stop it.
          * --env is not a secret channel: argv is visible to ps. Values are
            never echoed on stderr.

        See runtime/eggui-vm/README.md for error codes and exit codes.
        """

    public static func parse(_ arguments: [String]) throws -> CLICommand {
        guard let first = arguments.first else { return .help }
        switch first {
        case "--help", "-h", "help":
            return .help
        case "version":
            let flags = try parseValueFlags(Array(arguments.dropFirst()), allowed: [], bools: ["--json"])
            return .version(json: flags.bools.contains("--json"))
        case "probe":
            let allowed = Set(["--kernel", "--initfs", "--image-store", "--manifest"])
            let flags = try parseValueFlags(Array(arguments.dropFirst()), allowed: allowed, bools: ["--json"])
            return .probe(
                ProbeOptions(
                    json: flags.bools.contains("--json"),
                    kernel: flags.values["--kernel"],
                    initfs: flags.values["--initfs"],
                    imageStore: flags.values["--image-store"],
                    manifest: flags.values["--manifest"]
                )
            )
        case "run":
            let options = try parseRun(Array(arguments.dropFirst()))
            try options.validate()
            return .run(options)
        default:
            throw RuntimeFailure(.usage, "unknown subcommand '\(first)' (expected version, probe or run)")
        }
    }

    private struct ParsedFlags {
        var values: [String: String] = [:]
        var bools: Set<String> = []
    }

    private static func parseValueFlags(
        _ arguments: [String],
        allowed: Set<String>,
        bools: Set<String>
    ) throws -> ParsedFlags {
        var result = ParsedFlags()
        var index = 0
        while index < arguments.count {
            let token = arguments[index]
            if token == "--help" || token == "-h" {
                throw RuntimeFailure(.usage, "--help must be used without a subcommand")
            }
            guard token.hasPrefix("--") else {
                throw RuntimeFailure(.usage, "unexpected argument '\(token)'")
            }
            let (key, inline) = splitOption(token)
            if bools.contains(key) {
                guard inline == nil else {
                    throw RuntimeFailure(.usage, "option '\(key)' does not take a value")
                }
                if result.bools.contains(key) {
                    throw RuntimeFailure(.usage, "duplicate option '\(key)'")
                }
                result.bools.insert(key)
                index += 1
                continue
            }
            guard allowed.contains(key) else {
                throw RuntimeFailure(.usage, "unknown option '\(key)'")
            }
            if result.values[key] != nil {
                throw RuntimeFailure(.usage, "duplicate option '\(key)'")
            }
            let value: String
            if let inline {
                value = inline
            } else {
                guard index + 1 < arguments.count else {
                    throw RuntimeFailure(.usage, "option '\(key)' needs a value")
                }
                value = arguments[index + 1]
                index += 1
            }
            guard !value.isEmpty else {
                throw RuntimeFailure(.usage, "option '\(key)' needs a non-empty value")
            }
            result.values[key] = value
            index += 1
        }
        return result
    }

    private static func parseRun(_ arguments: [String]) throws -> RunOptions {
        let known = Set([
            "--image", "--image-digest", "--image-store", "--kernel", "--initfs",
            "--initfs-digest", "--workspace", "--home", "--home-size-mb",
            "--seed-dir", "--cpus", "--memory-mb", "--rootfs-size-mb", "--network",
            "--user", "--grace-seconds", "--stdin-eof-grace-seconds",
            "--stop-timeout-seconds", "--parent-death-fd", "--env",
        ])
        var values: [String: String] = [:]
        var envArguments: [String] = []
        var seen: Set<String> = []
        var command: [String] = []
        var separatorSeen = false
        var index = 0
        while index < arguments.count {
            let token = arguments[index]
            if token == "--" {
                separatorSeen = true
                command = Array(arguments.dropFirst(index + 1))
                break
            }
            if token == "--help" || token == "-h" {
                throw RuntimeFailure(.usage, "--help must be used without a subcommand")
            }
            guard token.hasPrefix("--") else {
                throw RuntimeFailure(
                    .usage,
                    "unexpected argument '\(token)'; the guest command must follow '--'"
                )
            }
            let (key, inline) = splitOption(token)
            guard known.contains(key) else {
                throw RuntimeFailure(.usage, "unknown option '\(key)'")
            }
            // `--env` is the one repeatable option. Each occurrence is one
            // `NAME=VALUE` pair; validation happens once the set is complete so
            // duplicates and the caps are checked together.
            if key == "--env" {
                if let inline {
                    envArguments.append(inline)
                } else {
                    guard index + 1 < arguments.count else {
                        throw RuntimeFailure(.usage, "option '--env' needs a value")
                    }
                    envArguments.append(arguments[index + 1])
                    index += 1
                }
                index += 1
                continue
            }
            guard !seen.contains(key) else {
                throw RuntimeFailure(.usage, "duplicate option '\(key)'")
            }
            seen.insert(key)
            let value: String
            if let inline {
                value = inline
            } else {
                guard index + 1 < arguments.count else {
                    throw RuntimeFailure(.usage, "option '\(key)' needs a value")
                }
                value = arguments[index + 1]
                index += 1
            }
            guard !value.isEmpty else {
                throw RuntimeFailure(.usage, "option '\(key)' needs a non-empty value")
            }
            values[key] = value
            index += 1
        }
        guard separatorSeen else {
            throw RuntimeFailure(.usage, "missing '--' before the guest command")
        }
        guard !command.isEmpty else {
            throw RuntimeFailure(.usage, "missing guest command after '--'")
        }

        func required(_ key: String) throws -> String {
            guard let value = values[key] else {
                throw RuntimeFailure(.usage, "missing required option '\(key)'")
            }
            return value
        }
        func integer(_ key: String, default defaultValue: Int) throws -> Int {
            guard let raw = values[key] else { return defaultValue }
            guard let value = Int(raw) else {
                throw RuntimeFailure(.usage, "option '\(key)' must be an integer")
            }
            return value
        }
        func double(_ key: String, default defaultValue: Double) throws -> Double {
            guard let raw = values[key] else { return defaultValue }
            guard let value = Double(raw), value.isFinite else {
                throw RuntimeFailure(.usage, "option '\(key)' must be a number")
            }
            return value
        }

        let networkRaw = values["--network"] ?? NetworkMode.nat.rawValue
        guard let network = NetworkMode(rawValue: networkRaw) else {
            throw RuntimeFailure(.usage, "--network must be 'nat' or 'none'")
        }
        var parentDeathFD: Int32?
        if let raw = values["--parent-death-fd"] {
            guard let value = Int32(raw), value >= 0 else {
                throw RuntimeFailure(.usage, "--parent-death-fd must be a non-negative descriptor")
            }
            parentDeathFD = value
        } else if let raw = ProcessInfo.processInfo.environment["EGGUI_VM_PARENT_FD"],
            let value = Int32(raw), value >= 0
        {
            parentDeathFD = value
        }

        return RunOptions(
            image: try required("--image"),
            imageDigest: values["--image-digest"],
            imageStore: try required("--image-store"),
            kernel: try required("--kernel"),
            initfs: try required("--initfs"),
            initfsDigest: values["--initfs-digest"],
            workspace: try required("--workspace"),
            home: try required("--home"),
            homeSizeMB: try integer("--home-size-mb", default: 2048),
            seedDir: values["--seed-dir"],
            cpus: try integer("--cpus", default: 2),
            memoryMB: try integer("--memory-mb", default: 2048),
            rootfsSizeMB: try integer("--rootfs-size-mb", default: 4096),
            network: network,
            user: values["--user"] ?? "root",
            env: try GuestEnvironment.parse(envArguments),
            command: command,
            graceSeconds: try double("--grace-seconds", default: 10),
            stdinEOFGraceSeconds: try double("--stdin-eof-grace-seconds", default: 30),
            stopTimeoutSeconds: try double("--stop-timeout-seconds", default: 20),
            parentDeathFD: parentDeathFD
        )
    }

    private static func splitOption(_ token: String) -> (key: String, value: String?) {
        guard let equals = token.firstIndex(of: "=") else {
            return (token, nil)
        }
        return (String(token[..<equals]), String(token[token.index(after: equals)...]))
    }
}
