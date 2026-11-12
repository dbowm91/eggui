import Containerization
import Darwin
import Foundation

/// The `eggui-vm run` supervisor.
///
/// Invariants:
/// * guest stdout is relayed byte-for-byte to fd 1 and nothing else is written
///   there;
/// * exactly one `eggui-vm: ready` line is written to stderr after start;
/// * every exit path calls `container.stop()` (bounded);
/// * a guest that exits on its own keeps its exit code.
public enum Runner {
    private enum SuperviseOutcome: Sendable {
        case guest(Int32)
        case forced
        case failed(String)
    }

    public static func run(
        _ options: RunOptions,
        diagnostics: Diagnostics = .standard
    ) async throws -> Int32 {
        FileDescriptorFlags.ignoreSIGPIPE()
        FileDescriptorFlags.suppressSIGPIPE(STDOUT_FILENO)
        FileDescriptorFlags.suppressSIGPIPE(STDERR_FILENO)

        // `CLI.parse` already validated `--env`; re-checking here keeps the
        // "refuse before any image or store work" rule true for a caller that
        // builds `RunOptions` directly. The message names the variable only.
        try GuestEnvironment.validate(options.env)

        guard BuildInfo.hostArchitecture == "arm64" else {
            throw RuntimeFailure(
                .unsupportedHost,
                "virtualization requires Apple silicon; host is \(BuildInfo.hostArchitecture)"
            )
        }
        if let fd = options.parentDeathFD, fcntl(fd, F_GETFD) < 0 {
            throw RuntimeFailure(.usage, "--parent-death-fd \(fd) is not an open descriptor")
        }

        let prepared = try await Runtime.prepare(options, diagnostics: diagnostics)

        let controller = ShutdownController(
            graceSeconds: options.graceSeconds,
            stdinGraceSeconds: options.stdinEOFGraceSeconds,
            stopTimeoutSeconds: options.stopTimeoutSeconds,
            onDiagnostic: { diagnostics.line($0) }
        )
        let stdin = FileDescriptorReader(fd: STDIN_FILENO) {
            controller.stdinClosed()
        }
        await controller.setStdinCloser { stdin.finish() }
        let stdout = FileDescriptorWriter(fd: STDOUT_FILENO) { _ in
            controller.parentLost()
        }
        let stderr = FileDescriptorWriter(fd: STDERR_FILENO)

        let container: LinuxContainer
        do {
            container = try Runtime.makeContainer(
                prepared,
                options: options,
                stdin: stdin,
                stdout: stdout,
                stderr: stderr
            )
        } catch {
            throw RuntimeFailure(.bootFailed, "cannot construct VM configuration: \(error)")
        }
        await controller.attach(container)

        do {
            try await container.create()
        } catch {
            await ContainerStop.bounded(container, seconds: options.stopTimeoutSeconds)
            throw RuntimeFailure(
                FailureClassifier.classifyCreateFailure(error),
                "cannot create VM: \(error)"
            )
        }

        do {
            try await container.start()
        } catch {
            await ContainerStop.bounded(container, seconds: options.stopTimeoutSeconds)
            throw RuntimeFailure(.bootFailed, "cannot start VM: \(error)")
        }

        let signalMonitor = SignalMonitor(signals: [SIGTERM, SIGINT]) { number in
            controller.signal(number)
        }
        let parentMonitor = ParentDeathMonitor(fd: options.parentDeathFD) {
            controller.parentLost()
        }
        defer {
            signalMonitor.cancel()
            parentMonitor.cancel()
        }

        diagnostics.ready()

        let outcome = await supervise(container: container, controller: controller)

        switch outcome {
        case .guest(let code):
            // A force-stop can make `wait()` return a SIGKILL code (137)
            // before the controller's own completion event is observed.
            // Report the documented forced code instead of leaking the
            // implementation detail.
            if await controller.hasForced() {
                await controller.guestExited()
                return await controller.forcedExitCode()
            }
            await controller.guestExited()
            let stopCompleted = await ContainerStop.bounded(
                container,
                seconds: options.stopTimeoutSeconds
            )
            recordCleanStop(
                prepared.cleanStopMarker,
                stopCompleted: stopCompleted,
                diagnostics: diagnostics
            )
            return code

        case .forced:
            return await controller.forcedExitCode()

        case .failed(let message):
            if await controller.hasForced() {
                return await controller.forcedExitCode()
            }
            await controller.guestExited()
            await ContainerStop.bounded(container, seconds: options.stopTimeoutSeconds)
            throw RuntimeFailure(.runtimeFailed, "guest wait failed: \(message)")
        }
    }

    /// Record that the writable layer may be reused on the next boot.
    ///
    /// Reached only from the `.guest` branch: the guest exited on its own and
    /// no force-stop was observed. The layer still counts as clean only when
    /// `container.stop()` returned inside its deadline. Every other path
    /// (forced stop, signal, parent loss, create/start failure, thrown error)
    /// leaves the layer unmarked, so the next run recreates it.
    private static func recordCleanStop(
        _ marker: CleanStopMarker,
        stopCompleted: Bool,
        diagnostics: Diagnostics
    ) {
        do {
            try marker.record(guestExited: true, stopCompleted: stopCompleted)
        } catch {
            // A marker we could not write only costs one reformat next time;
            // it must not change the guest's exit code.
            diagnostics.line("could not record an orderly writable layer: \(error)")
        }
    }

    /// Race the guest's exit against the shutdown controller's force-stop.
    ///
    /// Unstructured tasks are intentional: if the force-stop wins, a `wait()`
    /// that never returns must not keep `withTaskGroup` alive. Process exit
    /// tears the VM down.
    private static func supervise(
        container: LinuxContainer,
        controller: ShutdownController
    ) async -> SuperviseOutcome {
        let (stream, continuation) = AsyncStream.makeStream(of: SuperviseOutcome.self)
        let waitTask = Task {
            do {
                let status = try await container.wait()
                continuation.yield(.guest(status.exitCode))
            } catch {
                continuation.yield(.failed(String(describing: error)))
            }
            continuation.finish()
        }
        let forcedTask = Task {
            await controller.awaitForced()
            continuation.yield(.forced)
            continuation.finish()
        }
        let outcome = await stream.first { _ in true } ?? .forced
        forcedTask.cancel()
        _ = waitTask
        return outcome
    }
}
