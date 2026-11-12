import Foundation

/// Why the helper is shutting the VM down.
public enum ShutdownTrigger: String, Sendable, Equatable, CaseIterable {
    case sigterm
    case sigint
    case stdinEOF
    case parentLoss

    /// Conventional shell exit code reported when the guest had to be
    /// force-stopped because of this trigger. A guest that exits on its own
    /// always keeps its own exit code.
    public var forcedExitCode: Int32 {
        switch self {
        case .sigint: return 130
        case .sigterm: return 143
        case .parentLoss: return 143
        case .stdinEOF: return 124
        }
    }

    /// Signal forwarded to the guest for a graceful stop, if any.
    public var forwardedSignal: ShutdownSignal? {
        switch self {
        case .sigterm, .parentLoss: return .terminate
        case .sigint: return .interrupt
        case .stdinEOF: return nil
        }
    }
}

/// Signals the helper forwards into the guest.
public enum ShutdownSignal: Int32, Sendable, Equatable {
    case interrupt = 2
    case terminate = 15
}

/// Timers owned by the shutdown state machine.
public enum ShutdownDeadline: String, Sendable, Equatable {
    /// Grace period after a termination trigger before force-stopping.
    case grace
    /// Drain window after stdin EOF before force-stopping.
    case stdinEOF
}

/// Inputs to the shutdown state machine.
public enum ShutdownEvent: Sendable, Equatable {
    case terminate(ShutdownTrigger)
    case stdinEOF
    case deadline(ShutdownDeadline)
    case guestExited
}

/// Side effects the supervisor must perform.
public enum ShutdownAction: Sendable, Equatable {
    case forwardSignal(ShutdownSignal)
    case schedule(ShutdownDeadline, at: Double)
    case cancelTimers
    case forceStop(exitCode: Int32)
}

/// Observable phase of the shutdown state machine.
public enum ShutdownPhase: Sendable, Equatable {
    case running
    case terminating(trigger: ShutdownTrigger, deadline: Double)
    case draining(deadline: Double)
    case forced(exitCode: Int32)
    case finished
}

/// Deterministic shutdown policy used by the supervisor and its unit tests.
///
/// Time is injected as monotonic seconds so tests never sleep. The machine has
/// one job: decide when to forward a signal, when to force-stop, and which exit
/// code to report. Actually killing the VM is the controller's job.
public struct ShutdownMachine: Sendable {
    public let graceSeconds: Double
    public let stdinGraceSeconds: Double
    public private(set) var phase: ShutdownPhase = .running

    public init(graceSeconds: Double, stdinGraceSeconds: Double) {
        self.graceSeconds = max(0, graceSeconds)
        self.stdinGraceSeconds = max(0, stdinGraceSeconds)
    }

    public mutating func handle(_ event: ShutdownEvent, now: Double) -> [ShutdownAction] {
        switch event {
        case .guestExited:
            guard phase != .finished else { return [] }
            phase = .finished
            return [.cancelTimers]

        case .stdinEOF:
            guard case .running = phase else { return [] }
            let deadline = now + stdinGraceSeconds
            phase = .draining(deadline: deadline)
            return [.schedule(.stdinEOF, at: deadline)]

        case .terminate(let trigger):
            switch phase {
            case .running, .draining:
                let deadline = now + graceSeconds
                phase = .terminating(trigger: trigger, deadline: deadline)
                var actions: [ShutdownAction] = [.cancelTimers]
                if let signal = trigger.forwardedSignal {
                    actions.append(.forwardSignal(signal))
                }
                actions.append(.schedule(.grace, at: deadline))
                return actions
            case .terminating, .forced, .finished:
                // First trigger wins; a second signal does not shorten or
                // restart the grace period.
                return []
            }

        case .deadline(.grace):
            guard case .terminating(let trigger, _) = phase else { return [] }
            let code = trigger.forcedExitCode
            phase = .forced(exitCode: code)
            return [.forceStop(exitCode: code)]

        case .deadline(.stdinEOF):
            guard case .draining = phase else { return [] }
            let code = ShutdownTrigger.stdinEOF.forcedExitCode
            phase = .forced(exitCode: code)
            return [.forceStop(exitCode: code)]
        }
    }
}
