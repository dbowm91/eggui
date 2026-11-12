import Foundation
import Testing

@testable import EgguiVMRuntime

@Suite("Manifest validation")
struct ManifestTests {
    private let digest = "sha256:" + String(repeating: "d", count: 64)

    private func manifestJSON(
        formatVersion: Int = 1,
        helperVersion: String = "0.1.0",
        commit: String = "7723232d1832e059f2a092bc3377f844ec7b3803",
        kernelURL: String = "https://example.com/kernel",
        kernelSHA: String? = nil,
        license: String = "GPL-2.0-only"
    ) -> Data {
        let sha = kernelSHA ?? digest
        let json = """
            {
              "format_version": \(formatVersion),
              "helper_version": "\(helperVersion)",
              "containerization_commit": "\(commit)",
              "kernel": {
                "url": "\(kernelURL)",
                "sha256": "\(sha)",
                "size": 18883072,
                "license": "\(license)",
                "source_url": "https://example.com/kernel-source"
              },
              "initfs": {
                "url": "https://example.com/initfs",
                "sha256": "\(digest)",
                "license": "Apache-2.0",
                "source_url": "https://example.com/initfs-source"
              },
              "build": {
                "created_at": "2026-11-11T00:00:00Z",
                "swift_version": "6.3.3",
                "target": "arm64-apple-macosx26.0"
              }
            }
            """
        return Data(json.utf8)
    }

    @Test func validManifestDecodes() throws {
        let manifest = try ManifestLoader.decode(manifestJSON())
        #expect(manifest.formatVersion == 1)
        #expect(manifest.kernel.size == 18_883_072)
        #expect(manifest.build?.target == "arm64-apple-macosx26.0")
    }

    @Test func formatVersionMismatch() {
        expectFailure(.manifestInvalid) {
            _ = try ManifestLoader.decode(manifestJSON(formatVersion: 2))
        }
    }

    @Test func helperVersionMustBeSemantic() {
        expectFailure(.manifestInvalid) {
            _ = try ManifestLoader.decode(manifestJSON(helperVersion: "latest"))
        }
    }

    @Test func commitMustBeFortyHexCharacters() {
        expectFailure(.manifestInvalid) {
            _ = try ManifestLoader.decode(manifestJSON(commit: "abc"))
        }
        expectFailure(.manifestInvalid) {
            _ = try ManifestLoader.decode(manifestJSON(commit: String(repeating: "Z", count: 40)))
        }
    }

    @Test func artifactURLsMustBeHTTPS() {
        expectFailure(.manifestInvalid) {
            _ = try ManifestLoader.decode(manifestJSON(kernelURL: "http://example.com/kernel"))
        }
        expectFailure(.manifestInvalid) {
            _ = try ManifestLoader.decode(manifestJSON(kernelURL: "file:///tmp/kernel"))
        }
    }

    @Test func artifactDigestMustBeSHA256() {
        expectFailure(.manifestInvalid) {
            _ = try ManifestLoader.decode(manifestJSON(kernelSHA: "sha256:abc"))
        }
    }

    @Test func licenseMustNotBeEmpty() {
        expectFailure(.manifestInvalid) {
            _ = try ManifestLoader.decode(manifestJSON(license: ""))
        }
    }

    @Test func loadMissingManifest() {
        expectFailure(.manifestInvalid) {
            _ = try ManifestLoader.load(path: "/definitely/not/a/manifest.json")
        }
    }

    @Test func malformedJSON() {
        expectFailure(.manifestInvalid) {
            _ = try ManifestLoader.decode(Data("{}".utf8))
        }
    }

    @Test func pinValidationDirectly() {
        let pin = ArtifactPin(
            url: "https://example.com/a",
            sha256: digest,
            license: "MIT",
            sourceURL: "https://example.com/source"
        )
        expectNoFailure {
            try ManifestLoader.validatePin(pin, name: "kernel")
        }
        var broken = pin
        broken.size = -1
        expectFailure(.manifestInvalid) {
            try ManifestLoader.validatePin(broken, name: "kernel")
        }
    }
}
