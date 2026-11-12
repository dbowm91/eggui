import Containerization
import Foundation

/// One guest environment entry supplied with `--env NAME=VALUE`.
///
/// The helper never inherits the host environment and never reads an
/// environment file. Entries are validated at parse time so a bad value is
/// refused before any image, store or VM work.
///
/// A value is **not** a secret channel: the helper's argv is visible to any
/// local process through `ps`. Only non-secret configuration such as a path or
/// a mode belongs here; credentials stay in the read-only seed directory.
public struct EnvironmentEntry: Sendable, Equatable, Hashable {
    /// The most entries one `run` may supply.
    public static let maxEntries = 32
    /// The most total `NAME=VALUE` bytes one `run` may supply.
    public static let maxBytes = 4096

    public let name: String
    public let value: String

    /// A validated entry.
    public init(name: String, value: String) throws {
        try GuestEnvironment.validateName(name)
        try GuestEnvironment.validateValue(value, name: name)
        self.name = name
        self.value = value
    }

    /// Parse one `NAME=VALUE` token. The name is everything before the first
    /// `=`, so a value may itself contain `=`, spaces and any other byte except
    /// NUL and newline.
    public init(argument: String) throws {
        guard let separator = argument.firstIndex(of: "=") else {
            throw RuntimeFailure(.usage, "--env must be NAME=VALUE")
        }
        let name = String(argument[..<separator])
        let value = String(argument[argument.index(after: separator)...])
        try self.init(name: name, value: value)
    }

    /// The `NAME=VALUE` form handed to the guest process configuration.
    public var assignment: String { "\(name)=\(value)" }

    /// UTF-8 length of `assignment`.
    public var byteCount: Int { name.utf8.count + 1 + value.utf8.count }
}

/// The guest environment for one run.
///
/// The image default is a single `PATH` entry, exactly what
/// `LinuxProcessConfiguration` supplies when nothing is set. With no `--env`
/// the helper therefore produces today's environment byte-for-byte; with
/// `--env PATH=...` the caller's set replaces the default, because a second
/// `PATH` entry would be ambiguous inside the guest.
public enum GuestEnvironment {
    /// The environment a guest gets when `--env` is absent.
    public static var imageDefault: [String] {
        ["PATH=\(LinuxProcessConfiguration.defaultPath)"]
    }

    /// `[A-Za-z_][A-Za-z0-9_]*`, checked over ASCII scalars only.
    public static func validateName(_ name: String) throws {
        guard !name.isEmpty else {
            throw RuntimeFailure(.usage, "--env name is empty")
        }
        for (index, scalar) in name.unicodeScalars.enumerated() {
            let underscore = scalar.value == 0x5F
            let ok =
                isASCIILetter(scalar) || underscore
                || (index > 0 && isASCIIDigit(scalar))
            guard ok else {
                throw RuntimeFailure(
                    .usage,
                    "--env name '\(name)' must match [A-Za-z_][A-Za-z0-9_]*"
                )
            }
        }
    }

    /// Values may be any byte except NUL and newline. The message names the
    /// variable, never the value.
    public static func validateValue(_ value: String, name: String) throws {
        for scalar in value.unicodeScalars {
            switch scalar.value {
            case 0x00:
                throw RuntimeFailure(.usage, "--env value for '\(name)' contains a NUL byte")
            case 0x0A:
                throw RuntimeFailure(.usage, "--env value for '\(name)' contains a newline")
            default:
                continue
            }
        }
    }

    /// Cross-entry rules: unique names, at most 32 entries and 4 KiB of
    /// `NAME=VALUE` bytes.
    public static func validate(_ entries: [EnvironmentEntry]) throws {
        guard entries.count <= EnvironmentEntry.maxEntries else {
            throw RuntimeFailure(
                .usage,
                "--env accepts at most \(EnvironmentEntry.maxEntries) entries"
            )
        }
        var seen = Set<String>()
        var bytes = 0
        for entry in entries {
            try validateName(entry.name)
            try validateValue(entry.value, name: entry.name)
            guard seen.insert(entry.name).inserted else {
                throw RuntimeFailure(.usage, "--env names '\(entry.name)' more than once")
            }
            bytes += entry.byteCount
            guard bytes <= EnvironmentEntry.maxBytes else {
                throw RuntimeFailure(
                    .usage,
                    "--env exceeds the \(EnvironmentEntry.maxBytes)-byte budget"
                )
            }
        }
    }

    /// Parse the raw `NAME=VALUE` tokens collected from repeated `--env`.
    public static func parse(_ arguments: [String]) throws -> [EnvironmentEntry] {
        var entries: [EnvironmentEntry] = []
        entries.reserveCapacity(arguments.count)
        for argument in arguments {
            guard entries.count < EnvironmentEntry.maxEntries else {
                throw RuntimeFailure(
                    .usage,
                    "--env accepts at most \(EnvironmentEntry.maxEntries) entries"
                )
            }
            entries.append(try EnvironmentEntry(argument: argument))
        }
        try validate(entries)
        return entries
    }

    /// The `LinuxProcessConfiguration.environmentVariables` value for a run.
    public static func resolved(_ entries: [EnvironmentEntry]) -> [String] {
        if entries.contains(where: { $0.name == "PATH" }) {
            return entries.map(\.assignment)
        }
        return imageDefault + entries.map(\.assignment)
    }

    private static func isASCIILetter(_ scalar: Unicode.Scalar) -> Bool {
        switch scalar.value {
        case 0x41...0x5A, 0x61...0x7A: return true
        default: return false
        }
    }

    private static func isASCIIDigit(_ scalar: Unicode.Scalar) -> Bool {
        switch scalar.value {
        case 0x30...0x39: return true
        default: return false
        }
    }
}
