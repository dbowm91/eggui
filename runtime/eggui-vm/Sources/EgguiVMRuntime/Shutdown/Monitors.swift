import Darwin
import Foundation

/// Watches host signals without letting their default action kill the helper.
///
/// `SIGTERM` and `SIGINT` are ignored so the dispatch sources own delivery.
/// The handler must be cheap; it normally hops onto `ShutdownController`.
public final class SignalMonitor: @unchecked Sendable {
    private let lock = NSLock()
    private var sources: [DispatchSourceSignal] = []

    public init(signals: [Int32], queue: DispatchQueue = .global(qos: .userInitiated), handler: @escaping @Sendable (Int32) -> Void) {
        for number in signals {
            _ = Darwin.signal(number, SIG_IGN)
            let source = DispatchSource.makeSignalSource(signal: number, queue: queue)
            source.setEventHandler { handler(number) }
            source.resume()
            sources.append(source)
        }
    }

    public func cancel() {
        lock.lock()
        let current = sources
        sources.removeAll()
        lock.unlock()
        for source in current {
            source.cancel()
        }
    }

    deinit {
        cancel()
    }
}

/// Detects the death of the process that owns the helper.
///
/// The preferred mechanism is a pipe supplied by the parent: the parent holds
/// the write end and the helper owns the read end, so EOF means the parent is
/// gone even if a PID was reused. Without a pipe the monitor falls back to a
/// kernel process source (`EVFILT_PROC`) for the current parent, with a
/// `getppid()` check only as the initial "already orphaned" test.
public final class ParentDeathMonitor: @unchecked Sendable {
    private let lock = NSLock()
    private var source: DispatchSourceProtocol?
    private var fired = false
    private let onDeath: @Sendable () -> Void

    /// - Parameter fd: An inherited read descriptor whose EOF signals parent
    ///   death, or `nil` to use the process-source fallback.
    public init(fd: Int32?, onDeath: @escaping @Sendable () -> Void) {
        self.onDeath = onDeath
        FileDescriptorFlags.suppressSIGPIPE(fd ?? -1)

        if let fd, fd >= 0 {
            let source = DispatchSource.makeReadSource(fileDescriptor: fd, queue: .global(qos: .userInitiated))
            source.setEventHandler { [weak self] in
                self?.fire()
            }
            source.setCancelHandler {
                Darwin.close(fd)
            }
            self.source = source
            source.resume()
            return
        }

        let parent = getppid()
        guard parent > 1 else {
            // Already re-parented to launchd before the monitor existed.
            fire()
            return
        }
        let source = DispatchSource.makeProcessSource(
            identifier: parent,
            eventMask: .exit,
            queue: .global(qos: .userInitiated)
        )
        source.setEventHandler { [weak self] in
            self?.fire()
        }
        self.source = source
        source.resume()
    }

    private func fire() {
        lock.lock()
        guard !fired else {
            lock.unlock()
            return
        }
        fired = true
        lock.unlock()
        onDeath()
    }

    public func cancel() {
        lock.lock()
        let current = source
        source = nil
        lock.unlock()
        current?.cancel()
    }

    deinit {
        cancel()
    }
}
