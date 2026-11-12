import Containerization
import Darwin
import Foundation

/// A `ReaderStream` that feeds the guest process from a raw file descriptor.
///
/// The read loop runs in a detached task because `read(2)` is blocking and the
/// `ReaderStream` protocol is push-based. Bytes are yielded exactly as read;
/// the helper never re-frames stdin. When the descriptor reaches EOF (or
/// fails) the stream finishes and `onEOF` runs exactly once so the supervisor
/// can start its bounded drain window.
public final class FileDescriptorReader: ReaderStream, @unchecked Sendable {
    public let fd: Int32
    private let chunkSize: Int
    private let onEOF: (@Sendable () -> Void)?
    private let lock = NSLock()
    private var started = false
    private var continuation: AsyncStream<Data>.Continuation?

    public init(
        fd: Int32,
        chunkSize: Int = 64 * 1024,
        onEOF: (@Sendable () -> Void)? = nil
    ) {
        self.fd = fd
        self.chunkSize = max(1, chunkSize)
        self.onEOF = onEOF
        FileDescriptorFlags.suppressSIGPIPE(fd)
    }

    public func stream() -> AsyncStream<Data> {
        lock.lock()
        let alreadyStarted = started
        started = true
        lock.unlock()
        guard !alreadyStarted else {
            return AsyncStream { $0.finish() }
        }

        let fd = self.fd
        let chunkSize = self.chunkSize
        let onEOF = self.onEOF
        return AsyncStream(bufferingPolicy: .unbounded) { streamContinuation in
            lock.lock()
            continuation = streamContinuation
            lock.unlock()
            let task = Task.detached(priority: .userInitiated) {
                var buffer = [UInt8](repeating: 0, count: chunkSize)
                while !Task.isCancelled {
                    let count = buffer.withUnsafeMutableBytes { raw in
                        Darwin.read(fd, raw.baseAddress, raw.count)
                    }
                    if count > 0 {
                        streamContinuation.yield(Data(buffer[0..<Int(count)]))
                        continue
                    }
                    if count < 0 && errno == EINTR {
                        continue
                    }
                    break
                }
                streamContinuation.finish()
                onEOF?()
            }
            streamContinuation.onTermination = { _ in
                task.cancel()
            }
        }
    }

    /// Finish the guest's stdin without closing the caller's descriptor.
    ///
    /// Used when a graceful stop starts: the guest sees EOF immediately while
    /// the helper still owns fd 0 until it exits.
    public func finish() {
        lock.lock()
        let continuation = self.continuation
        lock.unlock()
        continuation?.finish()
    }
}
