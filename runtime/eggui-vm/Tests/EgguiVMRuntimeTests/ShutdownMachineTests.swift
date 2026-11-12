import Testing

@testable import EgguiVMRuntime

@Suite("Shutdown state machine")
struct ShutdownMachineTests {
    private func machine(grace: Double = 10, stdin: Double = 30) -> ShutdownMachine {
        ShutdownMachine(graceSeconds: grace, stdinGraceSeconds: stdin)
    }

    @Test func sigtermForwardsSignalAndSchedulesGrace() {
        var machine = machine()
        let actions = machine.handle(.terminate(.sigterm), now: 100)
        #expect(
            actions == [
                .cancelTimers,
                .forwardSignal(.terminate),
                .schedule(.grace, at: 110),
            ]
        )
        #expect(machine.phase == .terminating(trigger: .sigterm, deadline: 110))
    }

    @Test func sigintForwardsSIGINTAndUsesExit130() {
        var machine = machine()
        _ = machine.handle(.terminate(.sigint), now: 0)
        let actions = machine.handle(.deadline(.grace), now: 10)
        #expect(actions == [.forceStop(exitCode: 130)])
    }

    @Test func graceExpiryForcesStop() {
        var machine = machine(grace: 5)
        _ = machine.handle(.terminate(.sigterm), now: 0)
        let actions = machine.handle(.deadline(.grace), now: 5)
        #expect(actions == [.forceStop(exitCode: 143)])
        #expect(machine.phase == .forced(exitCode: 143))
    }

    @Test func stdinEOFStartsDrainWithoutForwarding() {
        var machine = machine(stdin: 30)
        let actions = machine.handle(.stdinEOF, now: 4)
        #expect(actions == [.schedule(.stdinEOF, at: 34)])
        #expect(machine.phase == .draining(deadline: 34))
    }

    @Test func stdinEOFForcesStopAtDeadline() {
        var machine = machine(stdin: 1)
        _ = machine.handle(.stdinEOF, now: 0)
        let actions = machine.handle(.deadline(.stdinEOF), now: 1)
        #expect(actions == [.forceStop(exitCode: 124)])
    }

    @Test func guestExitCancelsTimersAndDisablesForce() {
        var machine = machine()
        _ = machine.handle(.terminate(.sigterm), now: 0)
        #expect(machine.handle(.guestExited, now: 1) == [.cancelTimers])
        #expect(machine.phase == .finished)
        #expect(machine.handle(.deadline(.grace), now: 10) == [])
        #expect(machine.handle(.deadline(.stdinEOF), now: 11) == [])
    }

    @Test func secondTriggerDoesNotRestartGrace() {
        var machine = machine()
        _ = machine.handle(.terminate(.sigterm), now: 0)
        #expect(machine.handle(.terminate(.sigint), now: 3) == [])
        #expect(machine.handle(.terminate(.parentLoss), now: 4) == [])
    }

    @Test func terminateEscalatesFromStdinDrain() {
        var machine = machine(grace: 2, stdin: 30)
        _ = machine.handle(.stdinEOF, now: 0)
        let actions = machine.handle(.terminate(.parentLoss), now: 5)
        #expect(
            actions == [
                .cancelTimers,
                .forwardSignal(.terminate),
                .schedule(.grace, at: 7),
            ]
        )
    }

    @Test func staleDeadlineIsIgnored() {
        var machine = machine()
        #expect(machine.handle(.deadline(.grace), now: 0) == [])
        #expect(machine.handle(.deadline(.stdinEOF), now: 0) == [])
    }

    @Test func guestExitAfterForceCancelsTimers() {
        var machine = machine()
        _ = machine.handle(.terminate(.sigterm), now: 0)
        _ = machine.handle(.deadline(.grace), now: 10)
        #expect(machine.handle(.guestExited, now: 11) == [.cancelTimers])
    }

    @Test func zeroGraceIsImmediate() {
        var machine = machine(grace: 0)
        let actions = machine.handle(.terminate(.sigterm), now: 3)
        #expect(
            actions == [
                .cancelTimers,
                .forwardSignal(.terminate),
                .schedule(.grace, at: 3),
            ]
        )
    }

    @Test func parentLossUsesTermSignalAnd143() {
        var machine = machine(grace: 1)
        let actions = machine.handle(.terminate(.parentLoss), now: 0)
        #expect(actions.contains(.forwardSignal(.terminate)))
        #expect(machine.handle(.deadline(.grace), now: 1) == [.forceStop(exitCode: 143)])
    }
}
