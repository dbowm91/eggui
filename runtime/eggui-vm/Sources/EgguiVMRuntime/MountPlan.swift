import Foundation

/// The only host paths the helper is allowed to expose to the guest.
///
/// The runner builds this plan from validated paths and asserts it before
/// VM creation. There is no user-supplied guest destination anywhere in the
/// CLI, so an "absolute guest path" cannot be smuggled in.
public struct GuestMountPlan: Sendable, Equatable {
    public enum Kind: String, Sendable, Equatable {
        case workspace
        case home
        case seed
    }

    public struct Entry: Sendable, Equatable {
        public let kind: Kind
        public let source: String
        public let destination: String
        public let readOnly: Bool

        public init(kind: Kind, source: String, destination: String, readOnly: Bool) {
            self.kind = kind
            self.source = source
            self.destination = destination
            self.readOnly = readOnly
        }
    }

    public static let workspaceDestination = "/workspace"
    public static let seedDestination = "/run/eggui-seed"
    public static let homeDestinationPrefix = "/home/"

    public let entries: [Entry]

    public init(workspace: String, homeSource: String, homeDestination: String, seed: String?) {
        var entries = [
            Entry(
                kind: .workspace,
                source: workspace,
                destination: Self.workspaceDestination,
                readOnly: false
            ),
            Entry(
                kind: .home,
                source: homeSource,
                destination: homeDestination,
                readOnly: false
            ),
        ]
        if let seed {
            entries.append(
                Entry(
                    kind: .seed,
                    source: seed,
                    destination: Self.seedDestination,
                    readOnly: true
                )
            )
        }
        self.entries = entries
    }

    /// Validate the plan against the fixed allowlist.
    public func validate() throws {
        var destinations = Set<String>()
        var kinds = Set<Kind>()
        for entry in entries {
            guard entry.source.hasPrefix("/") else {
                throw RuntimeFailure(.mountFailed, "\(entry.kind.rawValue) mount source is not absolute")
            }
            guard !entry.source.contains("..") else {
                throw RuntimeFailure(.mountFailed, "\(entry.kind.rawValue) mount source contains '..'")
            }
            guard destinations.insert(entry.destination).inserted else {
                throw RuntimeFailure(.mountFailed, "duplicate guest mount destination \(entry.destination)")
            }
            guard kinds.insert(entry.kind).inserted else {
                throw RuntimeFailure(.mountFailed, "duplicate \(entry.kind.rawValue) mount")
            }
            switch entry.kind {
            case .workspace:
                guard entry.destination == Self.workspaceDestination, !entry.readOnly else {
                    throw RuntimeFailure(.mountFailed, "workspace must be writable at /workspace")
                }
            case .seed:
                guard entry.destination == Self.seedDestination, entry.readOnly else {
                    throw RuntimeFailure(.mountFailed, "seed must be read-only at /run/eggui-seed")
                }
            case .home:
                guard entry.destination.hasPrefix(Self.homeDestinationPrefix),
                    !entry.destination.contains(".."),
                    !entry.readOnly
                else {
                    throw RuntimeFailure(.mountFailed, "home must be writable under /home/")
                }
                let name = String(entry.destination.dropFirst(Self.homeDestinationPrefix.count))
                guard !name.isEmpty, !name.contains("/"), name != ".", name != ".." else {
                    throw RuntimeFailure(.mountFailed, "home destination is not /home/<user>")
                }
            }
        }
        guard kinds.contains(.workspace) else {
            throw RuntimeFailure(.mountFailed, "workspace mount is missing")
        }
        guard kinds.contains(.home) else {
            throw RuntimeFailure(.mountFailed, "home mount is missing")
        }
    }
}
