import Containerization
import Foundation

/// Bounded, idempotent container teardown.
///
/// `LinuxContainer.stop()` performs guest cleanup and VM shutdown. It must run
/// on every exit path, but it must never hang the helper: if the guest agent
/// stops responding, process exit tears down the VM anyway.
public enum ContainerStop {
    /// Attempt `container.stop()` and give up after `seconds`.
    ///
    /// - Returns: `true` only when `stop()` returned before the deadline.
    ///   `false` means the deadline elapsed first or `stop()` threw. Callers
    ///   that only need teardown ignore the result; the writable-layer
    ///   bookkeeping uses it to tell an orderly stop from a forced one.
    @discardableResult
    public static func bounded(_ container: LinuxContainer, seconds: Double) async -> Bool {
        let (stream, continuation) = AsyncStream.makeStream(of: Bool.self)
        let stopTask = Task {
            do {
                try await container.stop()
                continuation.yield(true)
            } catch {
                continuation.yield(false)
            }
            continuation.finish()
        }
        let timeoutTask = Task {
            try? await Task.sleep(for: .seconds(max(0.1, seconds)))
            continuation.yield(false)
            continuation.finish()
        }
        let completed = await stream.first { _ in true } ?? false
        timeoutTask.cancel()
        _ = stopTask
        return completed
    }
}
