import Darwin
import Foundation

/// A small advisory `flock` wrapper used to serialize filesystem preparation.
///
/// Two helpers can boot concurrently from the same image store; unpacking one
/// base rootfs twice or formatting one home twice must not corrupt either.
public final class FileLock {
    private var fd: Int32

    public init(path: String, code: RuntimeErrorCode, context: String) throws {
        let descriptor = open(path, O_CREAT | O_RDWR | O_CLOEXEC, 0o600)
        guard descriptor >= 0 else {
            throw RuntimeFailure(code, "cannot open \(context) lock: errno \(errno)")
        }
        while flock(descriptor, LOCK_EX) != 0 {
            if errno == EINTR { continue }
            let saved = errno
            close(descriptor)
            throw RuntimeFailure(code, "cannot lock \(context): errno \(saved)")
        }
        self.fd = descriptor
    }

    public func release() {
        guard fd >= 0 else { return }
        _ = flock(fd, LOCK_UN)
        close(fd)
        fd = -1
    }

    deinit {
        release()
    }
}
