import Foundation
import Testing

@testable import EgguiVMRuntime

@Suite("Guest environment")
struct GuestEnvironmentTests {
    @Test func namesFollowTheGuestPattern() {
        for name in ["PATH", "_", "A", "a_1", "_X9", "CODEGG_DAEMON_HOME", "HOME"] {
            expectNoFailure { _ = try EnvironmentEntry(name: name, value: "x") }
        }
        for name in ["", "1A", "A-B", "A B", "A.B", "Ünicode", "A\nB", "A=B"] {
            expectFailure(.usage) { _ = try EnvironmentEntry(name: name, value: "x") }
        }
    }

    @Test func valuesAllowEqualsSpacesAndEmpty() throws {
        let entry = try EnvironmentEntry(argument: "TOKEN=a=b c")
        #expect(entry.name == "TOKEN")
        #expect(entry.value == "a=b c")
        #expect(entry.assignment == "TOKEN=a=b c")
        #expect(entry.byteCount == 5 + 1 + 5)

        let empty = try EnvironmentEntry(argument: "EMPTY=")
        #expect(empty.value == "")
        #expect(empty.assignment == "EMPTY=")
    }

    @Test func valuesMayNotContainNulOrNewline() {
        expectFailure(.usage) { _ = try EnvironmentEntry(argument: "TOKEN=bad\0value") }
        expectFailure(.usage) { _ = try EnvironmentEntry(argument: "TOKEN=bad\nvalue") }
    }

    @Test func missingSeparatorIsRefusedWithoutEchoingTheToken() {
        do {
            _ = try EnvironmentEntry(argument: "hidden-value-without-separator")
            Issue.record("expected a usage refusal")
        } catch let failure as RuntimeFailure {
            #expect(failure.code == .usage)
            #expect(!failure.message.contains("hidden-value-without-separator"))
        } catch {
            Issue.record("unexpected error: \(error)")
        }
    }

    @Test func duplicateNamesAreRefused() {
        expectFailure(.usage) {
            _ = try GuestEnvironment.parse(["TOKEN=a", "OTHER=1", "TOKEN=b"])
        }
    }

    @Test func theThirtyThirdEntryIsRefused() {
        let entries = (0..<32).map { "VAR\($0)=1" }
        expectNoFailure { _ = try GuestEnvironment.parse(entries) }
        expectFailure(.usage) { _ = try GuestEnvironment.parse(entries + ["VAR32=1"]) }
    }

    @Test func theByteBudgetIsEnforced() {
        // `A=` is two bytes, so the value may be exactly `maxBytes - 2` long.
        let atCap = String(repeating: "x", count: EnvironmentEntry.maxBytes - 2)
        expectNoFailure { _ = try GuestEnvironment.parse(["A=\(atCap)"]) }
        expectFailure(.usage) { _ = try GuestEnvironment.parse(["A=\(atCap)x"]) }
    }

    @Test func noEntriesPreserveTheImageDefault() {
        #expect(
            GuestEnvironment.imageDefault
                == ["PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"]
        )
        #expect(GuestEnvironment.resolved([]) == GuestEnvironment.imageDefault)
    }

    @Test func entriesAreAppendedAfterTheDefaultPath() throws {
        let entries = try GuestEnvironment.parse([
            "HOME=/home/agent",
            "CODEGG_TUI_CONFIG=/run/eggui-seed/codegg.toml",
        ])
        let resolved = GuestEnvironment.resolved(entries)
        #expect(resolved.count == 3)
        #expect(resolved.first == GuestEnvironment.imageDefault[0])
        #expect(Array(resolved.dropFirst()) == entries.map(\.assignment))
    }

    @Test func pathMayBeOverridden() throws {
        let entries = try GuestEnvironment.parse(["PATH=/opt/bin", "HOME=/home/agent"])
        #expect(
            GuestEnvironment.resolved(entries)
                == ["PATH=/opt/bin", "HOME=/home/agent"]
        )
    }

    @Test func refusalsNeverEchoAValue() {
        let secret = "s3cret-value"
        let cases: [(String, [String])] = [
            ("duplicate", ["TOKEN=\(secret)", "TOKEN=\(secret)2"]),
            ("newline", ["TOKEN=\(secret)\n"]),
            ("nul", ["TOKEN=\(secret)\0"]),
            ("budget", ["A=" + String(repeating: secret, count: 400)]),
            ("invalid name", ["BAD NAME=\(secret)"]),
        ]
        for (label, arguments) in cases {
            do {
                _ = try GuestEnvironment.parse(arguments)
                Issue.record("\(label): expected a usage refusal")
            } catch let failure as RuntimeFailure {
                #expect(failure.code == .usage, "\(label)")
                #expect(
                    !failure.message.contains(secret),
                    "\(label) leaked a value: \(failure.message)"
                )
            } catch {
                Issue.record("\(label): unexpected error \(error)")
            }
        }
    }
}
