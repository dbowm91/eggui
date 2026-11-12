import Foundation
import Testing

@testable import EgguiVMRuntime

@Suite("Digests")
struct DigestTests {
    @Test func normalized() {
        let hex = String(repeating: "a", count: 64)
        #expect(Digest.normalized("sha256:" + hex) == "sha256:" + hex)
        #expect(Digest.normalized(String(repeating: "A", count: 64)) == "sha256:" + hex)
        #expect(Digest.normalized("sha256:abc") == nil)
        #expect(Digest.normalized("md5:" + hex) == nil)
        #expect(Digest.normalized("") == nil)
    }

    @Test func verify() throws {
        let digest = String(repeating: "a", count: 64)
        try Digest.verify(expected: digest, actual: "sha256:" + digest, context: "image")
        expectFailure(.digestMismatch) {
            try Digest.verify(
                expected: digest,
                actual: String(repeating: "b", count: 64),
                context: "image"
            )
        }
        expectFailure(.usage) {
            try Digest.verify(expected: "nope", actual: digest, context: "image")
        }
    }

    @Test func knownSHA256() {
        #expect(
            Digest.sha256Hex(Data("abc".utf8))
                == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        )
    }

    @Test func fileDigest() throws {
        let url = FileManager.default.temporaryDirectory
            .appendingPathComponent("eggui-digest-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: url) }
        try Data("abc".utf8).write(to: url)
        #expect(
            try Digest.sha256File(url.path)
                == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        )
    }

    @Test func tokenAndShortToken() {
        let digest = "sha256:" + String(repeating: "ab", count: 32)
        #expect(Digest.token(digest) == "sha256-" + String(repeating: "ab", count: 32))
        #expect(Digest.shortToken(digest) == String(repeating: "ab", count: 8))
        #expect(Digest.token("weird/name:tag") == "weird_name_tag")
    }

    @Test func pinnedDigestInReference() {
        let digest = "sha256:" + String(repeating: "c", count: 64)
        #expect(Digest.pinnedDigest(inReference: "alpine:3.20@\(digest)") == digest)
        #expect(Digest.pinnedDigest(inReference: "alpine:3.20") == nil)
        #expect(Digest.pinnedDigest(inReference: "alpine@sha256:short") == nil)
    }
}
