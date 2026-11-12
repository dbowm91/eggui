import ContainerizationEXT4
import Darwin
import Foundation
import SystemPackage
import Testing

@testable import EgguiVMRuntime

/// Regression coverage for the second-boot defect: a forced VM stop left the
/// writable layer dirty, the helper trusted it because the ext4 magic was
/// intact, and the next boot failed during guest setup.
@Suite("Writable layer lifecycle")
struct WritableLayerTests {
    private let digest = "sha256:" + String(repeating: "a", count: 64)
    private let sizeMB = 8

    // MARK: - Reuse rules

    /// A valid layer with no clean-stop marker is unproven and must be
    /// rebuilt. The test compares on-disk identity only; it never writes
    /// inside the ext4.
    @Test func writableLayerWithoutMarkerIsRecreated() throws {
        try withTemporaryDirectory { root in
            let layout = RuntimeLayout(storeRoot: root.appendingPathComponent("store").path)
            try layout.prepare()
            let workspaceKey = layout.workspaceKey(canonicalWorkspace: "/tmp/eggui-ws")

            let first = try Runtime.ensureWritableLayer(
                layout: layout,
                workspaceKey: workspaceKey,
                imageDigest: digest,
                sizeMB: sizeMB
            )
            let marker = layout.cleanStopMarkerPath(writableLayerPath: first)
            #expect(Ext4Image.isValid(first))
            #expect(!FileManager.default.fileExists(atPath: marker))
            let before = try identity(of: first)

            let second = try Runtime.ensureWritableLayer(
                layout: layout,
                workspaceKey: workspaceKey,
                imageDigest: digest,
                sizeMB: sizeMB
            )
            let after = try identity(of: second)

            #expect(second == first)
            #expect(
                after.inode != before.inode,
                "a layer without a clean marker must be reformatted, not reused"
            )
            #expect(after.birth != before.birth, "the layer was not recreated")
            #expect(after.head != before.head, "the reformatted superblock should differ (filesystem UUID)")
            #expect(after.size == before.size)
            #expect(!FileManager.default.fileExists(atPath: marker))
        }
    }

    /// A layer that records an orderly stop is reused unchanged. The marker is
    /// consumed by the hand-off, so the same layer is unproven until a new
    /// orderly stop is recorded.
    @Test func writableLayerWithMarkerIsReused() throws {
        try withTemporaryDirectory { root in
            let layout = RuntimeLayout(storeRoot: root.appendingPathComponent("store").path)
            try layout.prepare()
            let workspaceKey = layout.workspaceKey(canonicalWorkspace: "/tmp/eggui-ws")

            let first = try Runtime.ensureWritableLayer(
                layout: layout,
                workspaceKey: workspaceKey,
                imageDigest: digest,
                sizeMB: sizeMB
            )
            let markerPath = layout.cleanStopMarkerPath(writableLayerPath: first)
            let marker = CleanStopMarker(path: markerPath)
            #expect(try marker.record(guestExited: true, stopCompleted: true))
            let before = try identity(of: first)

            let second = try Runtime.ensureWritableLayer(
                layout: layout,
                workspaceKey: workspaceKey,
                imageDigest: digest,
                sizeMB: sizeMB
            )
            let after = try identity(of: second)

            #expect(second == first)
            #expect(after.inode == before.inode, "a proven layer must be reused, not reformatted")
            #expect(after.birth == before.birth)
            #expect(after.size == before.size)
            #expect(after.head == before.head)
            #expect(!marker.isWritten, "the clean marker is single-use and must be consumed")
        }
    }

    /// A marker cannot launder a file that is not an ext4 image.
    @Test func markerDoesNotMakeANonExt4LayerReusable() throws {
        try withTemporaryDirectory { root in
            let layout = RuntimeLayout(storeRoot: root.appendingPathComponent("store").path)
            try layout.prepare()
            let workspaceKey = layout.workspaceKey(canonicalWorkspace: "/tmp/eggui-ws")
            let path = layout.writableLayerPath(workspaceKey: workspaceKey, imageDigest: digest)
            let marker = layout.cleanStopMarkerPath(writableLayerPath: path)

            let parent = (path as NSString).deletingLastPathComponent
            try FileManager.default.createDirectory(atPath: parent, withIntermediateDirectories: true)
            try Data(repeating: 0, count: 16 * 1024).write(to: URL(filePath: path))
            try CleanStopMarker(path: marker).record(guestExited: true, stopCompleted: true)
            #expect(!Ext4Image.isValid(path))

            _ = try Runtime.ensureWritableLayer(
                layout: layout,
                workspaceKey: workspaceKey,
                imageDigest: digest,
                sizeMB: sizeMB
            )
            #expect(Ext4Image.isValid(path))
            #expect(!FileManager.default.fileExists(atPath: marker))
        }
    }

    // MARK: - Marker semantics

    /// Only `guest exited on its own` plus `stop returned inside its deadline`
    /// writes the marker. A forced stop never does.
    @Test func markerIsWrittenOnlyAfterAnOrderlyStop() throws {
        try withTemporaryDirectory { root in
            let marker = CleanStopMarker(path: root.appendingPathComponent("writable.ext4.clean").path)

            // Forced stop: the guest never exited on its own.
            #expect(try marker.record(guestExited: false, stopCompleted: true) == false)
            // Guest exited, but the bounded stop missed its deadline.
            #expect(try marker.record(guestExited: true, stopCompleted: false) == false)
            #expect(!marker.isWritten)

            #expect(try marker.record(guestExited: true, stopCompleted: true))
            #expect(marker.isWritten)

            try marker.clear()
            #expect(!marker.isWritten)
        }
    }

    @Test func markerPathSitsNextToTheLayerInsideItsDirectory() {
        let layout = RuntimeLayout(storeRoot: "/tmp/store")
        let layer = layout.writableLayerPath(workspaceKey: "abc123", imageDigest: digest)
        let marker = layout.cleanStopMarkerPath(writableLayerPath: layer)
        let directory = (layer as NSString).deletingLastPathComponent
        #expect(marker == layer + ".clean")
        #expect(marker != layer)
        #expect(marker.hasPrefix(directory + "/"))
        #expect(marker.contains("/eggui/workspaces/abc123/"))
    }

    // MARK: - Journal

    /// Both persistent, dirty-prone images are formatted with a JBD2 journal
    /// in `data=ordered` mode. The plain formatter is the control that proves
    /// the superblock offsets used here.
    @Test func persistentImagesCarryAnOrderedJournal() throws {
        try withTemporaryDirectory { root in
            let journaled = root.appendingPathComponent("journaled.ext4").path
            let plainPath = root.appendingPathComponent("plain.ext4").path

            let journaledFormatter = try Runtime.makeFormatter(journaled, sizeMB: sizeMB)
            try journaledFormatter.close()
            let plainFormatter = try EXT4.Formatter(
                FilePath(plainPath),
                minDiskSize: UInt64(sizeMB).mib()
            )
            try plainFormatter.close()

            #expect(Ext4Image.isValid(journaled))
            #expect(Ext4Image.isValid(plainPath))

            let journaledBlock = try superblock(of: journaled)
            let plainBlock = try superblock(of: plainPath)

            // s_journal_inum (superblock offset 0xE0) is inode 8 when JBD2 is
            // present and zero without a journal.
            #expect(readUInt32LE(plainBlock, at: 0xE0) == 0)
            #expect(readUInt32LE(journaledBlock, at: 0xE0) == 8)

            // s_default_mount_opts (superblock offset 0x100): 0x0040 is
            // `data=ordered` (Containerization's DefaultMountOpts).
            #expect(readUInt32LE(plainBlock, at: 0x100) == 0)
            #expect(readUInt32LE(journaledBlock, at: 0x100) == 0x0040)

            // `minDiskSize` is usable capacity: the journal is additive.
            #expect(try fileSize(journaled) > UInt64(sizeMB).mib())
        }
    }

    // MARK: - Helpers

    private struct FileIdentity {
        let inode: UInt64
        let birth: Int64
        let size: UInt64
        let head: Data
    }

    private func identity(of path: String) throws -> FileIdentity {
        var info = stat()
        #expect(stat(path, &info) == 0, "stat failed for \(path)")
        let handle = try #require(FileHandle(forReadingAtPath: path))
        defer { try? handle.close() }
        let head = try handle.read(upToCount: 8192) ?? Data()
        // Nanoseconds since the epoch; `st_birthtimespec` is APFS creation
        // time and changes whenever the layer is deleted and reformatted.
        let birth = Int64(info.st_birthtimespec.tv_sec) * 1_000_000_000
            + Int64(info.st_birthtimespec.tv_nsec)
        return FileIdentity(
            inode: UInt64(info.st_ino),
            birth: birth,
            size: UInt64(info.st_size),
            head: head
        )
    }

    private func fileSize(_ path: String) throws -> UInt64 {
        var info = stat()
        guard stat(path, &info) == 0 else { return 0 }
        return UInt64(info.st_size)
    }

    /// The first 512 bytes of the superblock, which starts at offset 1024.
    private func superblock(of path: String) throws -> Data {
        let handle = try #require(FileHandle(forReadingAtPath: path))
        defer { try? handle.close() }
        try handle.seek(toOffset: 1024)
        let data = try handle.read(upToCount: 512) ?? Data()
        #expect(data.count == 512)
        return data
    }

    private func readUInt32LE(_ data: Data, at offset: Int) -> UInt32 {
        guard data.count >= offset + 4 else { return 0 }
        return data.withUnsafeBytes { raw in
            let base = raw.bindMemory(to: UInt8.self)
            return UInt32(base[offset])
                | UInt32(base[offset + 1]) << 8
                | UInt32(base[offset + 2]) << 16
                | UInt32(base[offset + 3]) << 24
        }
    }
}
