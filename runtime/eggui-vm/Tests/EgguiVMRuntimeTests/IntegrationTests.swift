import Darwin
import Foundation
import Testing

@testable import EgguiVMRuntime

/// Real-VM test, gated behind `EGGUI_VM_IT=1`.
///
/// It exercises the signed helper executable, not the test process, because
/// Virtualization.framework requires `com.apple.security.virtualization` on
/// the process that creates the VM.
@Suite("Real VM", .serialized)
struct IntegrationTests {
    private var packageRoot: URL {
        URL(filePath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
    }

    private func helperPath() -> String {
        ProcessInfo.processInfo.environment["EGGUI_VM_IT_HELPER"]
            ?? packageRoot.appendingPathComponent(".build/release/eggui-vm").path
    }

    private func kernelPath() -> String {
        ProcessInfo.processInfo.environment["EGGUI_VM_IT_KERNEL"]
            ?? "/tmp/eggui-vm-spike/artifacts/opt/kata/share/kata-containers/vmlinux-6.18.56-208"
    }

    private func imageStore() -> String {
        ProcessInfo.processInfo.environment["EGGUI_VM_IT_STORE"]
            ?? "/tmp/eggui-vm-spike/store"
    }

    private func signedWithVirtualization(_ path: String) -> Bool {
        let process = Process()
        process.executableURL = URL(filePath: "/usr/bin/codesign")
        process.arguments = ["-d", "--entitlements", ":-", path]
        let pipe = Pipe()
        process.standardOutput = pipe
        process.standardError = pipe
        do {
            try process.run()
        } catch {
            return false
        }
        process.waitUntilExit()
        let data = pipe.fileHandleForReading.readDataToEndOfFile()
        return String(decoding: data, as: UTF8.self).contains(Probe.virtualizationEntitlement)
    }

    @Test(.enabled(if: ProcessInfo.processInfo.environment["EGGUI_VM_IT"] == "1"))
    func helperBootsVMAndPersists() throws {
        let helper = try requireHelper()

        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("eggui-vm-it-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: root) }
        let workspace = root.appendingPathComponent("workspace")
        try FileManager.default.createDirectory(at: workspace, withIntermediateDirectories: true)
        let home = root.appendingPathComponent("home.ext4").path

        let first = try runHelper(
            helper: helper,
            workspace: workspace.path,
            home: home,
            command: [
                "/bin/sh", "-lc",
                "printf ok > /workspace/probe && printf persisted > /home/agent/state && cat /workspace/probe",
            ]
        )
        #expect(first.status == 0, "stderr: \(first.stderr)")
        #expect(first.stdout == "ok")
        #expect(
            try String(contentsOf: workspace.appendingPathComponent("probe"), encoding: .utf8)
                == "ok"
        )
        #expect(first.readyCount == 1)

        let second = try runHelper(
            helper: helper,
            workspace: workspace.path,
            home: home,
            command: ["/bin/sh", "-lc", "cat /workspace/probe && cat /home/agent/state"]
        )
        #expect(second.status == 0, "stderr: \(second.stderr)")
        #expect(second.stdout == "okpersisted")
        #expect(second.readyCount == 1)
    }

    /// Requirement: a `--env` value reaches the guest intact, including `=` and
    /// spaces, and never appears on the helper's stderr.
    @Test(.enabled(if: ProcessInfo.processInfo.environment["EGGUI_VM_IT"] == "1"))
    func guestEnvironmentValueArrivesIntact() throws {
        let helper = try requireHelper()
        let value = "hello=world from the guest"

        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("eggui-vm-it-env-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: root) }
        let workspace = root.appendingPathComponent("workspace")
        try FileManager.default.createDirectory(at: workspace, withIntermediateDirectories: true)
        let home = root.appendingPathComponent("home.ext4").path

        let run = try runHelper(
            helper: helper,
            workspace: workspace.path,
            home: home,
            environment: ["EGGUI_TEST_VALUE=\(value)"],
            command: ["/bin/sh", "-lc", "printf \"%s\" \"$EGGUI_TEST_VALUE\""]
        )
        #expect(run.status == 0, "stderr: \(run.stderr)")
        #expect(run.stdout == value)
        #expect(!run.stderr.contains(value), "the value leaked to stderr: \(run.stderr)")
        #expect(run.readyCount == 1)
    }

    /// A variable that was never supplied is not present in the guest.
    @Test(.enabled(if: ProcessInfo.processInfo.environment["EGGUI_VM_IT"] == "1"))
    func guestEnvironmentLeavesUnsetVariablesAbsent() throws {
        let helper = try requireHelper()

        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("eggui-vm-it-env-unset-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: root) }
        let workspace = root.appendingPathComponent("workspace")
        try FileManager.default.createDirectory(at: workspace, withIntermediateDirectories: true)
        let home = root.appendingPathComponent("home.ext4").path

        let run = try runHelper(
            helper: helper,
            workspace: workspace.path,
            home: home,
            command: ["/bin/sh", "-lc", "printf \"%s\" \"${EGGUI_TEST_UNSET+present}\""]
        )
        #expect(run.status == 0, "stderr: \(run.stderr)")
        #expect(run.stdout.isEmpty)
        #expect(run.readyCount == 1)
    }

    /// Regression test for the second-boot defect: an orderly probe records
    /// the writable layer as clean; a force-stopped run over the same layer
    /// must not, and the next probe must rebuild the layer instead of booting
    /// the dirty filesystem.
    @Test(.enabled(if: ProcessInfo.processInfo.environment["EGGUI_VM_IT"] == "1"))
    func forcedStopDoesNotPoisonTheNextRun() throws {
        let helper = try requireHelper()

        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("eggui-vm-it-forced-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: root) }
        let workspace = root.appendingPathComponent("workspace")
        try FileManager.default.createDirectory(at: workspace, withIntermediateDirectories: true)
        let home = root.appendingPathComponent("home.ext4").path

        // 1. An orderly run on a fresh workspace records a clean layer.
        let first = try runHelper(
            helper: helper,
            workspace: workspace.path,
            home: home,
            command: ["/bin/sh", "-lc", "printf first > /workspace/probe && printf ready"]
        )
        #expect(first.status == 0, "stderr: \(first.stderr)")
        #expect(first.stdout == "ready")
        #expect(first.readyCount == 1)

        let marker = try cleanStopMarker(workspace: workspace.path)
        #expect(
            FileManager.default.fileExists(atPath: marker),
            "an orderly stop must record the writable layer as clean"
        )

        // 2. A long-lived guest force-stopped by the stdin-EOF drain deadline
        //    uses the same layer and must not leave the old proof behind.
        let forced = try runHelper(
            helper: helper,
            workspace: workspace.path,
            home: home,
            extraArguments: ["--stdin-eof-grace-seconds", "8"],
            command: ["/bin/sh", "-lc", "printf started; exec sleep 300"]
        )
        #expect(forced.status == 124, "expected the stdin-EOF force stop; stderr: \(forced.stderr)")
        #expect(!FileManager.default.fileExists(atPath: marker), "a forced stop must not record a clean layer")

        // 3. The same workspace and image digest reuse the same layer path.
        //    It is unproven now, so the helper must recreate it; the probe has
        //    to run and see the workspace contents.
        let third = try runHelper(
            helper: helper,
            workspace: workspace.path,
            home: home,
            command: ["/bin/sh", "-lc", "cat /workspace/probe"]
        )
        #expect(third.status == 0, "stderr: \(third.stderr)")
        #expect(third.stdout == "first")
        #expect(third.readyCount == 1)
        #expect(
            FileManager.default.fileExists(atPath: marker),
            "the successful probe must record a fresh clean layer"
        )
    }

    private func requireHelper() throws -> String {
        let helper = helperPath()
        try #require(
            FileManager.default.isExecutableFile(atPath: helper),
            "helper not built at \(helper); run scripts/build.sh"
        )
        try #require(
            signedWithVirtualization(helper),
            "helper is not signed with \(Probe.virtualizationEntitlement); run scripts/build.sh"
        )
        try #require(
            FileManager.default.fileExists(atPath: kernelPath()),
            "kernel not found at \(kernelPath())"
        )
        try #require(
            FileManager.default.fileExists(atPath: imageStore()),
            "image store not found at \(imageStore())"
        )
        return helper
    }

    /// Marker path for the workspace's (single) writable layer. The helper
    /// keys the store by `realpath(workspace)`, so resolve it the same way.
    private func cleanStopMarker(workspace: String) throws -> String {
        let layout = RuntimeLayout(storeRoot: imageStore())
        let key = layout.workspaceKey(canonicalWorkspace: try Self.realPath(workspace))
        let workspaceDirectory = (layout.workspacesRoot as NSString)
            .appendingPathComponent(key)
        let entries = try FileManager.default.contentsOfDirectory(atPath: workspaceDirectory)
        let layerDirectories = entries.filter { entry in
            var isDirectory: ObjCBool = false
            let path = (workspaceDirectory as NSString).appendingPathComponent(entry)
            return FileManager.default.fileExists(atPath: path, isDirectory: &isDirectory)
                && isDirectory.boolValue
        }
        try #require(
            layerDirectories.count == 1,
            "expected one writable layer under \(workspaceDirectory), found \(layerDirectories)"
        )
        let layer = (workspaceDirectory as NSString)
            .appendingPathComponent(layerDirectories[0])
            .appending("/writable.ext4")
        return layout.cleanStopMarkerPath(writableLayerPath: layer)
    }

    private static func realPath(_ path: String) throws -> String {
        guard let pointer = realpath(path, nil) else {
            throw HelperError("cannot resolve \(path): errno \(errno)")
        }
        defer { free(pointer) }
        return String(cString: pointer)
    }

    private struct HelperError: Error, CustomStringConvertible {
        let description: String
        init(_ description: String) { self.description = description }
    }

    private struct HelperRun {
        let status: Int32
        let stdout: String
        let stderr: String
        let readyCount: Int
    }

    private func runHelper(
        helper: String,
        workspace: String,
        home: String,
        environment: [String] = [],
        extraArguments: [String] = [],
        command: [String]
    ) throws -> HelperRun {
        let process = Process()
        process.executableURL = URL(filePath: helper)
        process.arguments = [
            "run",
            "--image", "docker.io/library/alpine:3.20",
            "--image-store", imageStore(),
            "--kernel", kernelPath(),
            "--initfs", "ghcr.io/apple/containerization/vminit:0.54.0",
            "--workspace", workspace,
            "--home", home,
            "--network", "nat",
        ] + extraArguments + environment.flatMap { ["--env", $0] } + ["--"] + command
        process.standardInput = FileHandle(forReadingAtPath: "/dev/null")
        let stdout = Pipe()
        let stderr = Pipe()
        process.standardOutput = stdout
        process.standardError = stderr
        try process.run()
        process.waitUntilExit()
        let out = stdout.fileHandleForReading.readDataToEndOfFile()
        let err = stderr.fileHandleForReading.readDataToEndOfFile()
        let errorText = String(decoding: err, as: UTF8.self)
        let readyCount = errorText.split(separator: "\n").filter { $0 == "eggui-vm: ready" }.count
        return HelperRun(
            status: process.terminationStatus,
            stdout: String(decoding: out, as: UTF8.self),
            stderr: errorText,
            readyCount: readyCount
        )
    }
}
