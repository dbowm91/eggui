import Containerization
import ContainerizationError
import ContainerizationOCI
import Foundation

// Minimal OCI importer for the Coding 006 rootfs.
//
// It calls exactly the API the plan names:
//   Containerization.InitImage.create(reference:rootfs:platform:labels:imageStore:contentStore:)
// with a gzipped, numeric-owner rootfs tar and the helper's own ImageStore
// layout (`<store>/content`), so `eggui-vm run --image localhost/codegg-coding:0.1.0`
// resolves the locally imported image without a registry.

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data("mkimage: \(message)\n".utf8))
    exit(1)
}

func usage() -> Never {
    let text = """
    usage:
      mkimage create  --image-store <dir> --ref <reference> --rootfs <tar.gz> \
                      [--platform linux/arm64] [--label key=value ...]
      mkimage inspect --image-store <dir> --ref <reference>

    The image is written to the Containerization ImageStore at <dir>, the same
    layout `eggui-vm run --image-store <dir>` reads. Output is a single JSON
    document on stdout.
    """
    FileHandle.standardError.write(Data((text + "\n").utf8))
    exit(64)
}

struct Invocation {
    var command: String
    var imageStore: String = ""
    var reference: String?
    var rootfs: String?
    var platform: String = "linux/arm64"
    var labels: [String: String] = [:]
}

func parseInvocation() -> Invocation {
    var args = Array(CommandLine.arguments.dropFirst())
    guard let command = args.first, command == "create" || command == "inspect" else { usage() }
    args.removeFirst()
    var invocation = Invocation(command: command)
    var index = 0
    while index < args.count {
        let key = args[index]
        func value() -> String {
            index += 1
            guard index < args.count else { fail("missing value for \(key)") }
            return args[index]
        }
        switch key {
        case "--image-store": invocation.imageStore = value()
        case "--ref": invocation.reference = value()
        case "--rootfs": invocation.rootfs = value()
        case "--platform": invocation.platform = value()
        case "--label":
            let raw = value()
            guard let separator = raw.firstIndex(of: "=") else { fail("--label expects key=value") }
            invocation.labels[String(raw[..<separator])] = String(raw[raw.index(after: separator)...])
        case "--help", "-h": usage()
        default: fail("unknown argument \(key)")
        }
        index += 1
    }
    guard !invocation.imageStore.isEmpty else { fail("missing --image-store") }
    guard invocation.reference != nil else { fail("missing --ref") }
    return invocation
}

func emit(_ object: [String: Any]) {
    do {
        let data = try JSONSerialization.data(withJSONObject: object, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
        FileHandle.standardOutput.write(data)
        FileHandle.standardOutput.write(Data("\n".utf8))
    } catch {
        fail("cannot encode result: \(error)")
    }
}

func describe(reference: String, imageStore: ImageStore, platform: Platform) async throws -> [String: Any] {
    let image = try await imageStore.get(reference: reference)
    let index = try await image.index()
    let manifest = try await image.manifest(for: platform)
    let config = try await image.config(for: platform)
    let manifestDescriptor = try await image.descriptor(for: platform)

    var totalSize = Int(image.descriptor.size) + Int(manifestDescriptor.size) + Int(manifest.config.size)
    for layer in manifest.layers { totalSize += Int(layer.size) }

    var result: [String: Any] = [
        "reference": image.reference,
        "digest": image.digest,
        "mediaType": image.mediaType,
        "platform": platform.description,
        "total_size": totalSize,
        "index": [
            "digest": image.digest,
            "size": Int(image.descriptor.size),
            "manifests": index.manifests.count,
        ],
        "manifest": [
            "digest": manifestDescriptor.digest,
            "size": Int(manifestDescriptor.size),
            "mediaType": manifestDescriptor.mediaType,
        ],
        "config": [
            "digest": manifest.config.digest,
            "size": Int(manifest.config.size),
            "architecture": config.architecture,
            "os": config.os,
            "labels": config.config?.labels ?? [String: String](),
            "diffIDs": config.rootfs.diffIDs,
        ],
    ]
    if let layer = manifest.layers.first {
        result["layer"] = [
            "digest": layer.digest,
            "size": Int(layer.size),
            "mediaType": layer.mediaType,
        ]
    }
    return result
}

let invocation = parseInvocation()
let storeURL = URL(filePath: invocation.imageStore)
try FileManager.default.createDirectory(at: storeURL, withIntermediateDirectories: true)
let contentStore = try LocalContentStore(path: storeURL.appendingPathComponent("content"))
let imageStore = try ImageStore(path: storeURL, contentStore: contentStore)
let platform = try Platform(from: invocation.platform)
guard let reference = invocation.reference else { fail("missing --ref") }

switch invocation.command {
case "create":
    guard let rootfs = invocation.rootfs else { fail("missing --rootfs") }
    guard FileManager.default.fileExists(atPath: rootfs) else { fail("rootfs not found: \(rootfs)") }
    let started = Date()
    _ = try await InitImage.create(
        reference: reference,
        rootfs: URL(filePath: rootfs),
        platform: platform,
        labels: invocation.labels,
        imageStore: imageStore,
        contentStore: contentStore
    )
    var result = try await describe(reference: reference, imageStore: imageStore, platform: platform)
    result["import_seconds"] = String(format: "%.2f", Date().timeIntervalSince(started))
    emit(result)
case "inspect":
    emit(try await describe(reference: reference, imageStore: imageStore, platform: platform))
default:
    usage()
}
