import Foundation
import Testing

@testable import EgguiVMRuntime

@Suite("Argument parsing")
struct CLITests {
    private func runOptions(_ extra: [String] = []) throws -> RunOptions {
        var arguments = [
            "run",
            "--image", "docker.io/library/alpine:3.20",
            "--image-store", "/tmp/eggui-test/store",
            "--kernel", "/tmp/eggui-test/kernel",
            "--initfs", "ghcr.io/apple/containerization/vminit:0.54.0",
            "--workspace", "/tmp/eggui-test/workspace",
            "--home", "/tmp/eggui-test/home.ext4",
        ]
        arguments.append(contentsOf: extra)
        arguments.append(contentsOf: ["--", "/bin/sh", "-lc", "printf ok"])
        guard case .run(let options) = try CLI.parse(arguments) else {
            throw RuntimeFailure(.usage, "expected run")
        }
        return options
    }

    @Test func versionJSON() throws {
        guard case .version(let json) = try CLI.parse(["version", "--json"]) else {
            Issue.record("expected version")
            return
        }
        #expect(json)
    }

    @Test func probeOptions() throws {
        let command = try CLI.parse([
            "probe", "--json", "--kernel", "/k", "--initfs", "/i",
            "--image-store", "/s", "--manifest", "/m",
        ])
        guard case .probe(let options) = command else {
            Issue.record("expected probe")
            return
        }
        #expect(options.json)
        #expect(options.kernel == "/k")
        #expect(options.initfs == "/i")
        #expect(options.imageStore == "/s")
        #expect(options.manifest == "/m")
    }

    @Test func runDefaults() throws {
        let options = try runOptions()
        #expect(options.network == .nat)
        #expect(options.cpus == 2)
        #expect(options.memoryMB == 2048)
        #expect(options.rootfsSizeMB == 4096)
        #expect(options.homeSizeMB == 2048)
        #expect(options.user == "root")
        #expect(options.command == ["/bin/sh", "-lc", "printf ok"])
        #expect(options.parentDeathFD == nil)
    }

    @Test func inlineValuesAndParentDeathFD() throws {
        let options = try runOptions(["--cpus=4", "--network=none", "--parent-death-fd=7"])
        #expect(options.cpus == 4)
        #expect(options.network == .none)
        #expect(options.parentDeathFD == 7)
    }

    @Test func commandRequiresSeparator() {
        expectFailure(.usage) {
            _ = try CLI.parse([
                "run",
                "--image", "image", "--image-store", "/store", "--kernel", "/kernel",
                "--initfs", "/initfs", "--workspace", "/workspace", "--home", "/home.ext4",
                "/bin/sh",
            ])
        }
    }

    @Test func missingCommandIsRejected() {
        expectFailure(.usage) {
            _ = try CLI.parse([
                "run",
                "--image", "image", "--image-store", "/store", "--kernel", "/kernel",
                "--initfs", "/initfs", "--workspace", "/workspace", "--home", "/home.ext4", "--",
            ])
        }
    }

    @Test func duplicateOptionIsRejected() {
        expectFailure(.usage) {
            _ = try runOptions(["--image", "docker.io/library/debian:bookworm"])
        }
    }

    @Test func unknownOptionIsRejected() {
        expectFailure(.usage) {
            _ = try runOptions(["--not-a-flag"])
        }
    }

    @Test func invalidNetworkIsRejected() {
        expectFailure(.usage) {
            _ = try runOptions(["--network", "bridge"])
        }
    }

    @Test func boundsAreValidated() {
        expectFailure(.usage) { _ = try runOptions(["--cpus", "0"]) }
        expectFailure(.usage) { _ = try runOptions(["--memory-mb", "16"]) }
        expectFailure(.usage) { _ = try runOptions(["--rootfs-size-mb", "1"]) }
        expectFailure(.usage) { _ = try runOptions(["--home-size-mb", "0"]) }
        expectFailure(.usage) { _ = try runOptions(["--grace-seconds", "-1"]) }
        expectFailure(.usage) { _ = try runOptions(["--stdin-eof-grace-seconds", "99999"]) }
        expectFailure(.usage) { _ = try runOptions(["--stop-timeout-seconds", "0"]) }
        expectFailure(.usage) { _ = try runOptions(["--parent-death-fd", "-2"]) }
    }

    @Test func imageDigestShapeIsValidated() {
        expectNoFailure {
            _ = try runOptions(["--image-digest", String(repeating: "a", count: 64)])
        }
        expectFailure(.usage) {
            _ = try runOptions(["--image-digest", "sha256:xyz"])
        }
    }

    @Test func userSpecParsing() throws {
        let name = try UserSpec.parse("agent")
        #expect(name.name == "agent")
        #expect(name.numericUID == nil)
        #expect(name.guestHome == "/home/agent")

        let numeric = try UserSpec.parse("1000")
        #expect(numeric.numericUID == 1000)
        #expect(numeric.numericGID == nil)
        #expect(numeric.guestHome == "/home/agent")

        let pair = try UserSpec.parse("1000:1001")
        #expect(pair.numericUID == 1000)
        #expect(pair.numericGID == 1001)
        #expect(pair.numericIdentity?.uid == 1000)
        #expect(pair.numericIdentity?.gid == 1001)

        #expect(try UserSpec.parse("root").guestHome == "/home/agent")
        expectFailure(.usage) { _ = try UserSpec.parse("") }
        expectFailure(.usage) { _ = try UserSpec.parse("bad name") }
        expectFailure(.usage) { _ = try UserSpec.parse("1000:nope") }
        expectFailure(.usage) { _ = try UserSpec.parse("999999999999999999999") }
    }

    @Test func envDefaultsToEmpty() throws {
        let options = try runOptions()
        #expect(options.env.isEmpty)
        #expect(GuestEnvironment.resolved(options.env) == GuestEnvironment.imageDefault)
    }

    @Test func envFlagIsRepeatableInOrder() throws {
        let options = try runOptions([
            "--env", "HOME=/home/agent",
            "--env=CODEGG_TUI_CONFIG=/run/eggui-seed/codegg.toml",
        ])
        #expect(options.env.map(\.name) == ["HOME", "CODEGG_TUI_CONFIG"])
        #expect(options.env.last?.value == "/run/eggui-seed/codegg.toml")
    }

    @Test func envValuesKeepEqualsAndSpaces() throws {
        let options = try runOptions(["--env", "GREETING=hello world=1"])
        let expected = try EnvironmentEntry(argument: "GREETING=hello world=1")
        #expect(options.env == [expected])
        #expect(GuestEnvironment.resolved(options.env).last == "GREETING=hello world=1")
    }

    @Test func invalidEnvIsRejectedDuringParsing() {
        expectFailure(.usage) { _ = try runOptions(["--env", "1BAD=x"]) }
        expectFailure(.usage) { _ = try runOptions(["--env", "TOKEN=a\nb"]) }
        expectFailure(.usage) { _ = try runOptions(["--env", "TOKEN", "--env", "OTHER=1"]) }
        expectFailure(.usage) {
            _ = try runOptions(["--env", "TOKEN=a", "--env", "TOKEN=b"])
        }
        expectFailure(.usage) {
            _ = try CLI.parse([
                "run",
                "--image", "image", "--image-store", "/store", "--kernel", "/kernel",
                "--initfs", "/initfs", "--workspace", "/workspace", "--home", "/home.ext4",
                "--env",
            ])
        }
    }

    @Test func unknownSubcommand() {
        expectFailure(.usage) {
            _ = try CLI.parse(["frobnicate"])
        }
    }
}
