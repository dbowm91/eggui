import Darwin
import Foundation

/// The helper's diagnostic channel.
///
/// All helper output other than `version`, `probe` and the guest process's
/// own stdout is written here (stderr). The `ready` marker is emitted exactly
/// once per run, after the guest process has started.
public final class Diagnostics: @unchecked Sendable {
    public static let standard = Diagnostics(fd: STDERR_FILENO)

    private let fd: Int32
    private let lock = NSLock()
    private var readyWritten = false

    public init(fd: Int32) {
        self.fd = fd
        FileDescriptorFlags.suppressSIGPIPE(fd)
    }

    /// Write an unprefixed diagnostic line.
    public func line(_ text: String) {
        write("eggui-vm: \(text)\n")
    }

    /// Emit the single readiness marker.
    public func ready() {
        lock.lock()
        defer { lock.unlock() }
        guard !readyWritten else { return }
        readyWritten = true
        writeLocked("eggui-vm: ready\n")
    }

    /// Write a stable failure line: `eggui-vm: <code>: <message>`.
    public func failure(_ failure: RuntimeFailure) {
        line("\(failure.code.rawValue): \(failure.message)")
    }

    private func write(_ text: String) {
        lock.lock()
        defer { lock.unlock() }
        writeLocked(text)
    }

    private func writeLocked(_ text: String) {
        let data = Data(text.utf8)
        data.withUnsafeBytes { (raw: UnsafeRawBufferPointer) in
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
                return
            }
        }
    }
}
