import CryptoKit
import Foundation

/// OCI digest helpers. Digests are always normalized to `sha256:<lowercase hex>`.
public enum Digest {
    /// Normalize a digest string, or return nil when it is not a sha256 digest.
    public static func normalized(_ raw: String) -> String? {
        var value = raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if value.hasPrefix("sha256:") {
            value = String(value.dropFirst("sha256:".count))
        }
        guard value.count == 64, value.allSatisfy({ $0.isHexDigit }) else { return nil }
        return "sha256:" + value
    }

    /// Compare an expected and an actual digest.
    ///
    /// Throws `runtime_digest_mismatch`; never throws for a bad expectation
    /// shape (callers validate user input before this point).
    public static func verify(expected: String, actual: String, context: String) throws {
        guard let expected = normalized(expected) else {
            throw RuntimeFailure(.usage, "\(context): expected digest is not a sha256 digest")
        }
        guard let actual = normalized(actual) else {
            throw RuntimeFailure(.digestMismatch, "\(context): registry returned an invalid digest")
        }
        guard expected == actual else {
            throw RuntimeFailure(
                .digestMismatch,
                "\(context): expected \(expected), received \(actual)"
            )
        }
    }

    /// Filesystem-safe token for a digest, e.g. `sha256:ab12…` -> `sha256-ab12…`.
    public static func token(_ raw: String) -> String {
        if let normalized = normalized(raw) {
            return normalized.replacingOccurrences(of: ":", with: "-")
        }
        let sanitized = raw.map { character -> Character in
            character.isLetter || character.isNumber || character == "-" || character == "_"
                ? character : "_"
        }
        return String(sanitized)
    }

    /// First 16 hex characters of a digest, useful for stable container IDs.
    public static func shortToken(_ raw: String) -> String {
        let token = token(raw)
        if token.hasPrefix("sha256-") {
            return String(token.dropFirst("sha256-".count).prefix(16))
        }
        return String(token.prefix(16))
    }

    /// SHA-256 of in-memory data, lowercase hex.
    public static func sha256Hex(_ data: Data) -> String {
        SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
    }

    /// SHA-256 of a file, lowercase hex. Streams in 1 MiB chunks.
    public static func sha256File(_ path: String) throws -> String {
        let handle: FileHandle
        do {
            handle = try FileHandle(forReadingFrom: URL(fileURLWithPath: path))
        } catch {
            throw RuntimeFailure(.pathRejected, "cannot read file for digest: \(error.localizedDescription)")
        }
        defer { try? handle.close() }
        var hasher = SHA256()
        while true {
            let chunk: Data?
            do {
                chunk = try handle.read(upToCount: 1024 * 1024)
            } catch {
                throw RuntimeFailure(.runtimeFailed, "cannot read file for digest: \(error.localizedDescription)")
            }
            guard let chunk, !chunk.isEmpty else { break }
            hasher.update(data: chunk)
        }
        return hasher.finalize().map { String(format: "%02x", $0) }.joined()
    }

    /// Return the digest pinned in an OCI reference (`name:tag@sha256:…`), if any.
    public static func pinnedDigest(inReference reference: String) -> String? {
        guard let at = reference.lastIndex(of: "@") else { return nil }
        let suffix = String(reference[reference.index(after: at)...])
        return normalized(suffix)
    }
}
