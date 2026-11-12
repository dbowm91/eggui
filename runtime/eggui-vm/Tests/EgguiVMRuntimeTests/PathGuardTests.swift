import Darwin
import Foundation
import Testing

@testable import EgguiVMRuntime

@Suite("Path guards")
struct PathGuardTests {
    @Test func directoryMustBeAbsolute() {
        expectFailure(.pathRejected) {
            _ = try PathGuard.canonicalDirectory("relative/dir", role: "workspace")
        }
    }

    @Test func dotComponentsAreRejected() throws {
        try withTemporaryDirectory { root in
            let directory = root.appendingPathComponent("ws")
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            expectFailure(.pathRejected) {
                _ = try PathGuard.canonicalDirectory(root.path + "/./ws", role: "workspace")
            }
            expectFailure(.pathRejected) {
                _ = try PathGuard.canonicalDirectory(root.path + "/ws/../ws", role: "workspace")
            }
        }
    }

    @Test func missingAndNonDirectoryAreRejected() throws {
        try withTemporaryDirectory { root in
            expectFailure(.pathRejected) {
                _ = try PathGuard.canonicalDirectory(
                    root.appendingPathComponent("missing").path,
                    role: "workspace"
                )
            }
            let file = root.appendingPathComponent("file")
            try Data("x".utf8).write(to: file)
            expectFailure(.pathRejected) {
                _ = try PathGuard.canonicalDirectory(file.path, role: "workspace")
            }
        }
    }

    @Test func finalSymlinkIsRejectedForDirectory() throws {
        try withTemporaryDirectory { root in
            let target = root.appendingPathComponent("target")
            try FileManager.default.createDirectory(at: target, withIntermediateDirectories: true)
            let link = root.appendingPathComponent("link")
            try FileManager.default.createSymbolicLink(at: link, withDestinationURL: target)
            expectFailure(.pathRejected) {
                _ = try PathGuard.canonicalDirectory(link.path, role: "workspace")
            }
        }
    }

    @Test func canonicalDirectoryResolvesTemporaryPath() throws {
        try withTemporaryDirectory { root in
            let directory = root.appendingPathComponent("ws")
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            let canonical = try PathGuard.canonicalDirectory(directory.path, role: "workspace")
            #expect(canonical.hasPrefix("/"))
            #expect(FileManager.default.fileExists(atPath: canonical))
            #expect(!canonical.contains("/./"))
        }
    }

    @Test func rootIsRejectedAsWorkspace() {
        expectFailure(.pathRejected) {
            try PathGuard.rejectDangerousDirectory("/", role: "workspace")
        }
    }

    @Test func canonicalFileForCreationAllowsMissingFile() throws {
        try withTemporaryDirectory { root in
            let path = try PathGuard.canonicalFileForCreation(
                root.appendingPathComponent("home.ext4").path,
                role: "home"
            )
            #expect((path as NSString).lastPathComponent == "home.ext4")
        }
    }

    @Test func canonicalFileForCreationRejectsSymlinkAndDirectory() throws {
        try withTemporaryDirectory { root in
            let target = root.appendingPathComponent("target.ext4")
            try Data("x".utf8).write(to: target)
            let link = root.appendingPathComponent("link.ext4")
            try FileManager.default.createSymbolicLink(at: link, withDestinationURL: target)
            expectFailure(.pathRejected) {
                _ = try PathGuard.canonicalFileForCreation(link.path, role: "home")
            }

            let directory = root.appendingPathComponent("dir.ext4")
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            expectFailure(.pathRejected) {
                _ = try PathGuard.canonicalFileForCreation(directory.path, role: "home")
            }
        }
    }

    @Test func readableFileFollowsFinalSymlink() throws {
        try withTemporaryDirectory { root in
            let target = root.appendingPathComponent("kernel")
            try Data("kernel".utf8).write(to: target)
            let link = root.appendingPathComponent("current-kernel")
            try FileManager.default.createSymbolicLink(at: link, withDestinationURL: target)
            let canonical = try PathGuard.canonicalReadableFile(link.path, role: "kernel")
            #expect(FileManager.default.fileExists(atPath: canonical))
            #expect(try Data(contentsOf: URL(fileURLWithPath: canonical)) == Data("kernel".utf8))
        }
    }

    @Test func readableFileRejectsEmpty() throws {
        try withTemporaryDirectory { root in
            let empty = root.appendingPathComponent("empty")
            FileManager.default.createFile(atPath: empty.path, contents: Data())
            expectFailure(.pathRejected) {
                _ = try PathGuard.canonicalReadableFile(empty.path, role: "kernel")
            }
        }
    }

    @Test func prepareDirectoryCreatesMissingDirectory() throws {
        try withTemporaryDirectory { root in
            let parent = root.appendingPathComponent("store")
            try FileManager.default.createDirectory(at: parent, withIntermediateDirectories: true)
            let canonical = try PathGuard.prepareDirectory(
                parent.appendingPathComponent("nested").path,
                role: "image store"
            )
            var isDirectory: ObjCBool = false
            #expect(FileManager.default.fileExists(atPath: canonical, isDirectory: &isDirectory))
            #expect(isDirectory.boolValue)
        }
    }

    @Test func rejectsNULByte() {
        expectFailure(.pathRejected) {
            try PathGuard.rejectUnsafeSyntax("/tmp/with\0nul", role: "workspace")
        }
    }
}
