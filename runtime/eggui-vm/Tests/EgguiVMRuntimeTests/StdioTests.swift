import Darwin
import Foundation
import Testing

@testable import EgguiVMRuntime

private func makePipe() -> (read: Int32, write: Int32) {
    var descriptors: [Int32] = [0, 0]
    let result = descriptors.withUnsafeMutableBufferPointer { buffer in
        pipe(buffer.baseAddress!)
    }
    precondition(result == 0, "pipe failed")
    return (descriptors[0], descriptors[1])
}

private final class FlagBox: @unchecked Sendable {
    var value = false
}

@Suite("Stdio relay")
struct StdioTests {
    @Test func writerRelaysBytesExactly() throws {
        let path = FileManager.default.temporaryDirectory
            .appendingPathComponent("eggui-stdio-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: path) }
        let fd = open(path.path, O_WRONLY | O_CREAT | O_TRUNC, 0o600)
        #expect(fd >= 0)
        let writer = FileDescriptorWriter(fd: fd)
        let payload = Data((0..<300_000).map { UInt8($0 % 251) })
        try writer.write(payload)
        close(fd)
        #expect(try Data(contentsOf: path) == payload)
    }

    @Test func writerReportsEPIPEWithoutSIGPIPE() {
        FileDescriptorFlags.ignoreSIGPIPE()
        let descriptors = makePipe()
        close(descriptors.read)
        let box = FlagBox()
        let writer = FileDescriptorWriter(fd: descriptors.write) { error in
            if case .peerClosed = error { box.value = true }
        }
        var caught: StdioError?
        do {
            try writer.write(Data("x".utf8))
        } catch let error as StdioError {
            caught = error
        } catch {
            Issue.record("unexpected error: \(error)")
        }
        #expect(caught == .peerClosed(fd: descriptors.write))
        close(descriptors.write)
        #expect(box.value)
    }

    @Test func readerStreamsBytesAndReportsEOF() async {
        let descriptors = makePipe()
        let payload = Data("hello stdin".utf8)
        var received = Data()
        await confirmation("stdin EOF") { confirm in
            let reader = FileDescriptorReader(fd: descriptors.read) {
                confirm()
            }
            let written = payload.withUnsafeBytes { raw in
                Darwin.write(descriptors.write, raw.baseAddress, raw.count)
            }
            #expect(written == payload.count)
            close(descriptors.write)
            for await chunk in reader.stream() {
                received.append(chunk)
            }
        }
        #expect(received == payload)
    }

    @Test func readerFinishEndsStream() async {
        let descriptors = makePipe()
        let reader = FileDescriptorReader(fd: descriptors.read, onEOF: nil)
        var iterator = reader.stream().makeAsyncIterator()
        reader.finish()
        let first = await iterator.next()
        #expect(first == nil)
        close(descriptors.read)
        close(descriptors.write)
    }

    @Test func diagnosticsWritesReadyExactlyOnce() throws {
        let descriptors = makePipe()
        let diagnostics = Diagnostics(fd: descriptors.write)
        diagnostics.ready()
        diagnostics.ready()
        diagnostics.line("still alive")
        close(descriptors.write)

        let handle = FileHandle(fileDescriptor: descriptors.read, closeOnDealloc: false)
        let data = try handle.readToEnd() ?? Data()
        close(descriptors.read)
        let text = String(decoding: data, as: UTF8.self)
        let readyLines = text.split(separator: "\n").filter { $0 == "eggui-vm: ready" }
        #expect(readyLines.count == 1)
        #expect(text.contains("eggui-vm: still alive\n"))
    }
}
