import Containerization
import Darwin
import Foundation

/// Drives the shutdown state machine against a live container.
///
/// The controller is deliberately separate from `Runner`: the runner starts
/// the VM, registers monitors, then races `container.wait()` against
/// `awaitForced()`. Every path through the controller either lets the guest
/// exit on its own or force-stops the VM exactly once.
public actor ShutdownController {
    private var machine: ShutdownMachine
    private let stopTimeoutSeconds: Double
    private var onForwardSignal: (@Sendable (ShutdownSignal) -> Void)?
    private let onDiagnostic: (@Sendable (String) -> Void)?

    private var container: LinuxContainer?
    private var timerTask: Task<Void, Never>?
    private var didForceStop = false
    private var forcedExitCodeValue: Int32 = ShutdownTrigger.sigterm.forcedExitCode

    /// Finishes once a force-stop has been requested and attempted.
    public nonisolated let forced: AsyncStream<Void>
    private let forcedContinuation: AsyncStream<Void>.Continuation

    public init(
        graceSeconds: Double,
        stdinGraceSeconds: Double,
        stopTimeoutSeconds: Double,
        onForwardSignal: (@Sendable (ShutdownSignal) -> Void)? = nil,
        onDiagnostic: (@Sendable (String) -> Void)? = nil
    ) {
        self.machine = ShutdownMachine(graceSeconds: graceSeconds, stdinGraceSeconds: stdinGraceSeconds)
        self.stopTimeoutSeconds = max(0.1, stopTimeoutSeconds)
        self.onForwardSignal = onForwardSignal
        self.onDiagnostic = onDiagnostic
        (self.forced, self.forcedContinuation) = AsyncStream.makeStream(of: Void.self)
    }

    /// Attach the container once it has been created.
    public func attach(_ container: LinuxContainer) {
        self.container = container
    }

    /// Register the stdin finisher used when a graceful stop begins.
    public func setStdinCloser(_ closer: @escaping @Sendable () -> Void) {
        self.onForwardSignal = { _ in closer() }
    }

    /// Wait until the controller has force-stopped (or attempted to).
    public nonisolated func awaitForced() async {
        for await _ in forced {
            return
        }
    }

    public func forcedExitCode() -> Int32 {
        forcedExitCodeValue
    }

    public func hasForced() -> Bool {
        didForceStop
    }

    // MARK: - Nonisolated entrypoints for monitors

    public nonisolated func parentLost() {
        Task { await self.trigger(.parentLoss) }
    }

    public nonisolated func signal(_ number: Int32) {
        let trigger: ShutdownTrigger = number == Int32(SIGINT) ? .sigint : .sigterm
        Task { await self.trigger(trigger) }
    }

    public nonisolated func stdinClosed() {
        Task { await self.stdinEOF() }
    }

    // MARK: - State machine

    public func trigger(_ trigger: ShutdownTrigger) async {
        await apply(machine.handle(.terminate(trigger), now: Self.now))
    }

    public func stdinEOF() async {
        await apply(machine.handle(.stdinEOF, now: Self.now))
    }

    public func guestExited() async {
        timerTask?.cancel()
        timerTask = nil
        _ = await apply(machine.handle(.guestExited, now: Self.now))
    }

    private func deadlineReached(_ kind: ShutdownDeadline) async {
        await apply(machine.handle(.deadline(kind), now: Self.now))
    }

    private func apply(_ actions: [ShutdownAction]) async {
        for action in actions {
            switch action {
            case .cancelTimers:
                timerTask?.cancel()
                timerTask = nil

            case .forwardSignal(let signal):
                onForwardSignal?(signal)
                guard let container else { continue }
                let containerSignal: Signal
                switch signal {
                case .interrupt: containerSignal = .int
                case .terminate: containerSignal = .term
                }
                do {
                    try await container.kill(containerSignal)
                } catch {
                    onDiagnostic?("could not forward \(signal) to the guest: \(error)")
                }

            case .schedule(let kind, let at):
                schedule(kind, at: at)

            case .forceStop(let exitCode):
                await forceStop(exitCode: exitCode)
            }
        }
    }

    private func schedule(_ kind: ShutdownDeadline, at deadline: Double) {
        timerTask?.cancel()
        let delay = max(0, deadline - Self.now)
        timerTask = Task { [weak self] in
            if delay > 0 {
                try? await Task.sleep(for: .seconds(delay))
            }
            guard !Task.isCancelled else { return }
            await self?.deadlineReached(kind)
        }
    }

    private func forceStop(exitCode: Int32) async {
        guard !didForceStop else { return }
        didForceStop = true
        forcedExitCodeValue = exitCode
        onDiagnostic?("grace period elapsed; forcing VM stop")
        if let container {
            await ContainerStop.bounded(container, seconds: stopTimeoutSeconds)
        }
        forcedContinuation.yield(())
        forcedContinuation.finish()
    }

    /// Monotonic seconds.
    private static var now: Double {
        ProcessInfo.processInfo.systemUptime
    }
}
