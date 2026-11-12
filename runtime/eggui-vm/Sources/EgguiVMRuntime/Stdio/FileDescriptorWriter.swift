import Containerization
import Darwin
import Foundation

/// Errors raised while relaying bytes between the helper and its caller.
public enum StdioError: Error, Sendable, Equatable, CustomStringConvertible {
    /// A write could not complete.
    case writeFailed(fd: Int32, errno: Int32)
    /// A read could not complete.
    case readFailed(fd: Int32, errno: Int32)
    /// The peer closed the descriptor (`EPIPE`).
    case peerClosed(fd: Int32)

    public var description: String {
        switch self {
        case let .writeFailed(fd, code):
            return "write to fd \(fd) failed (errno \(code))"
        case let .readFailed(fd, code):
            return "read from fd \(fd) failed (errno \(code))"
        case let .peerClosed(fd):
            return "fd \(fd) closed by the peer"
        }
    }
}

/// File-descriptor flags shared by the stdio helpers.
public enum FileDescriptorFlags {
    /// Ask the kernel to return `EPIPE` instead of delivering `SIGPIPE`.
    ///
    /// The helper must survive a caller that exits mid-run: a `SIGPIPE` would
    /// terminate the helper before it can stop the VM, which is exactly the
    /// orphan case this runtime is designed to avoid.
    public static func suppressSIGPIPE(_ fd: Int32) {
        guard fd >= 0 else { return }
        _ = fcntl(fd, F_SETNOSIGPIPE, 1)
    }

    /// Ignore `SIGPIPE` process-wide as a second line of defence.
    public static func ignoreSIGPIPE() {
        _ = Darwin.signal(SIGPIPE, SIG_IGN)
    }
}

/// A `Writer` that relays bytes to a raw file descriptor.
///
/// Writes are exact: partial writes are retried until the buffer is drained
/// or a real error occurs. The descriptor is owned by the caller and is never
/// closed here, so relaying guest output cannot close the helper's stdout.
public final class FileDescriptorWriter: Writer, @unchecked Sendable {
    public let fd: Int32
    private let onFailure: (@Sendable (StdioError) -> Void)?

    public init(fd: Int32, onFailure: (@Sendable (StdioError) -> Void)? = nil) {
        self.fd = fd
        self.onFailure = onFailure
        FileDescriptorFlags.suppressSIGPIPE(fd)
    }

    public func write(_ data: Data) throws {
        guard !data.isEmpty else { return }
        try data.withUnsafeBytes { (raw: UnsafeRawBufferPointer) in
            guard let base = raw.baseAddress else { return }
            var offset = 0
            while offset < raw.count {
                let written = Darwin.write(fd, base.advanced(by: offset), raw.count - offset)
                if written > 0 {
                    offset += written
                    continue
                }
                if written < 0 && errno == EINTR {
                    continue
                }
                let code = errno
                let error: StdioError = code == EPIPE ? .peerClosed(fd: fd) : .writeFailed(fd: fd, errno: code)
                onFailure?(error)
                throw error
            }
        }
    }

    /// No-op by design. The helper does not own stdout/stderr.
    public func close() throws {}
}
