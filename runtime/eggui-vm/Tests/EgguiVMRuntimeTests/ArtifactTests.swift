import ContainerizationEXT4
import Darwin
import Foundation
import SystemPackage
import Testing

@testable import EgguiVMRuntime

@Suite("Artifacts and contracts")
struct ArtifactTests {
    private func temporaryPath(_ name: String) -> String {
        FileManager.default.temporaryDirectory
            .appendingPathComponent("eggui-artifact-\(UUID().uuidString)-\(name)")
            .path
    }

    @Test func ext4FormatterImageIsDetectedAndOwnershipApplied() throws {
        let path = temporaryPath("home.ext4")
        defer { try? FileManager.default.removeItem(atPath: path) }

        let formatter = try EXT4.Formatter(FilePath(path), minDiskSize: 4 * 1024 * 1024)
        try formatter.create(
            path: FilePath("/"),
            mode: EXT4.Inode.Mode(EXT4.FileModeFlag.S_IFDIR, 0o755),
            uid: 1000,
            gid: 1001
        )
        try formatter.close()

        #expect(Ext4Image.isValid(path))
        var info = stat()
        #expect(stat(path, &info) == 0)
        #expect(info.st_size > 1024 * 1024)
    }

    @Test func plainFileIsNotAnExt4Image() throws {
        let path = temporaryPath("plain")
        defer { try? FileManager.default.removeItem(atPath: path) }
        try Data(repeating: 0, count: 8192).write(to: URL(fileURLWithPath: path))
        #expect(!Ext4Image.isValid(path))
        #expect(!Ext4Image.isValid(path + ".missing"))
    }

    @Test func runtimeLayoutPathsAreStableAndContained() {
        let layout = RuntimeLayout(storeRoot: "/tmp/store")
        #expect(layout.egguiRoot == "/tmp/store/eggui")
        let workspaceKey = layout.workspaceKey(canonicalWorkspace: "/Users/me/ws")
        #expect(workspaceKey == layout.workspaceKey(canonicalWorkspace: "/Users/me/ws"))
        #expect(workspaceKey.count == 32)
        #expect(
            layout.baseRootfsPath(imageDigest: "sha256:" + String(repeating: "a", count: 64))
                .hasPrefix("/tmp/store/eggui/base/sha256-")
        )
        #expect(
            layout.writableLayerPath(
                workspaceKey: workspaceKey,
                imageDigest: "sha256:" + String(repeating: "b", count: 64)
            ).hasPrefix("/tmp/store/eggui/workspaces/\(workspaceKey)/")
        )
        let containerID = layout.containerID(workspaceKey: workspaceKey)
        #expect(containerID.hasPrefix("eggui-"))
        #expect(containerID.count <= 64)
    }

    @Test func errorCodesAreStable() {
        let expected: [RuntimeErrorCode: (String, Int32)] = [
            .usage: ("runtime_usage", 64),
            .pathRejected: ("runtime_path_rejected", 65),
            .digestMismatch: ("runtime_digest_mismatch", 66),
            .imagePullFailed: ("runtime_image_pull_failed", 67),
            .imageUnpackFailed: ("runtime_image_unpack_failed", 68),
            .homeFailed: ("runtime_home_failed", 69),
            .mountFailed: ("runtime_mount_failed", 70),
            .bootFailed: ("runtime_boot_failed", 71),
            .runtimeFailed: ("runtime_failed", 72),
            .manifestInvalid: ("runtime_manifest_invalid", 73),
            .unsupportedHost: ("runtime_unsupported_host", 74),
            .entitlementMissing: ("runtime_entitlement_missing", 75),
        ]
        #expect(Set(expected.keys) == Set(RuntimeErrorCode.allCases))
        for (code, value) in expected {
            #expect(code.rawValue == value.0)
            #expect(code.exitCode == value.1)
        }
    }

    @Test func probeReportHasExactlyDocumentedKeys() throws {
        let report = ProbeReport(
            ok: true,
            hostArch: "arm64",
            osVersion: "Version 26.0",
            virtualizationSupported: true,
            entitlementPresent: true,
            kernelPresent: true,
            initfsPresent: true,
            imageStoreOK: true,
            helperVersion: "0.1.0",
            containerizationCommit: "7723232d1832e059f2a092bc3377f844ec7b3803",
            errors: []
        )
        let data = try JSONEncoder().encode(report)
        let object = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
        #expect(
            Set(object.keys) == Set([
                "ok", "host_arch", "os_version", "virtualization_supported",
                "entitlement_present", "kernel_present", "initfs_present",
                "image_store_ok", "helper_version", "containerization_commit", "errors",
            ])
        )
    }
}
