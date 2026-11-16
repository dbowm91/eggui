import Containerization
import Darwin
import ContainerizationEXT4
import ContainerizationExtras
import ContainerizationOCI
import ContainerizationOS
import Foundation
import SystemPackage

/// Everything that must exist before a VM can boot.
public struct PreparedRuntime: Sendable {
    public let containerID: String
    public let kernel: Kernel
    public let rootfs: Containerization.Mount
    public let writableLayer: Containerization.Mount
    public let initfs: Containerization.Mount
    public let mounts: [Containerization.Mount]
    public let homeDestination: String
    public let bootLogURL: URL
    public let workspaceKey: String
    public let cleanStopMarker: CleanStopMarker
}

/// Host-side proof that a writable layer was left after an orderly stop.
///
/// The marker is a zero-length file next to `writable.ext4` inside the image
/// store; it is never part of a mount, so the guest can neither see nor forge
/// it. The proof is single-use: `Runtime.ensureWritableLayer` consumes it when
/// it hands the layer to a boot, so the layer is unproven from that moment
/// until a run records a new orderly stop. A forced stop, a signal, a
/// parent-death stop, a create/start failure, a thrown error or a crash all
/// leave the layer unmarked, and the next boot recreates it instead of
/// trusting a dirty ext4.
public struct CleanStopMarker: Sendable {
    public let path: String

    public init(path: String) {
        self.path = path
    }

    public var isWritten: Bool {
        FileManager.default.fileExists(atPath: path)
    }

    /// Remove a previous proof, restoring the layer's unproven state.
    public func clear() throws {
        guard isWritten else { return }
        do {
            try FileManager.default.removeItem(atPath: path)
        } catch {
            throw RuntimeFailure(.homeFailed, "cannot clear writable layer marker \(path): \(error)")
        }
    }

    /// Record the marker only when the run proved the layer clean: the guest
    /// exited on its own and the bounded `container.stop()` completed.
    ///
    /// - Returns: `true` when the marker was written. `false` leaves the layer
    ///   unproven, which is the correct outcome for a forced stop.
    @discardableResult
    public func record(guestExited: Bool, stopCompleted: Bool) throws -> Bool {
        guard guestExited, stopCompleted else { return false }
        do {
            try Data().write(to: URL(filePath: path), options: .atomic)
        } catch {
            throw RuntimeFailure(.homeFailed, "cannot record writable layer marker \(path): \(error)")
        }
        return true
    }
}

/// Image/rootfs/home/writable-layer preparation and container construction.
public enum Runtime {
    /// Validate host paths and prepare every on-disk artifact.
    ///
    /// Order matters: all host paths are canonicalized before any image store
    /// or filesystem is touched, so a rejected path cannot leave state behind.
    public static func prepare(
        _ options: RunOptions,
        diagnostics: Diagnostics = .standard
    ) async throws -> PreparedRuntime {
        let workspace = try PathGuard.canonicalDirectory(options.workspace, role: "workspace")
        let seed = try options.seedDir.map {
            try PathGuard.canonicalDirectory($0, role: "seed directory")
        }
        let homePath = try PathGuard.canonicalFileForCreation(options.home, role: "home image")
        let storeRoot = try PathGuard.prepareDirectory(options.imageStore, role: "image store")
        let kernelPath = try PathGuard.canonicalReadableFile(options.kernel, role: "kernel")

        let layout = RuntimeLayout(storeRoot: storeRoot)
        try layout.prepare()

        let store: ImageStore
        do {
            store = try ImageStore(path: URL(filePath: storeRoot))
        } catch {
            throw RuntimeFailure(.imagePullFailed, "cannot open image store \(storeRoot): \(error)")
        }

        let image: Containerization.Image
        do {
            image = try await store.get(reference: options.image, pull: true)
        } catch {
            throw RuntimeFailure(.imagePullFailed, "cannot pull image \(options.image): \(error)")
        }
        if let pinned = options.imageDigest {
            try Digest.verify(expected: pinned, actual: image.digest, context: "image \(options.image)")
        }
        if let referencePin = Digest.pinnedDigest(inReference: options.image) {
            try Digest.verify(
                expected: referencePin,
                actual: image.digest,
                context: "image \(options.image)"
            )
        }

        let workspaceKey = layout.workspaceKey(canonicalWorkspace: workspace)
        let rootfsPath = try await ensureBaseRootfs(
            image: image,
            layout: layout,
            workspaceKey: workspaceKey,
            sizeMB: options.rootfsSizeMB
        )
        // The base image is shared by every workspace that boots from it, so it
        // is attached read-only on the host. Apple's Virtualization framework
        // refuses a second read-write attachment of one disk image, which is
        // why two VMs could not boot from the same pinned image; the guest
        // mounts this layer read-only anyway and writes go to `writableLayer`.
        let rootfs = Containerization.Mount.block(
            format: "ext4",
            source: rootfsPath,
            destination: "/",
            options: ["ro"]
        )

        let initfs = try await prepareInitfs(options: options, store: store, layout: layout)

        let userSpec = options.userSpec
        let namedUserWritable = userSpec.name != nil && userSpec.name != "root"
        try ensureHome(
            path: homePath,
            sizeMB: options.homeSizeMB,
            identity: userSpec.numericIdentity,
            namedUserWritable: namedUserWritable,
            layout: layout
        )

        let writablePath = try ensureWritableLayer(
            layout: layout,
            workspaceKey: workspaceKey,
            imageDigest: image.digest,
            sizeMB: options.rootfsSizeMB
        )
        let writableLayer = Containerization.Mount.block(
            format: "ext4",
            source: writablePath,
            destination: "/",
            options: []
        )
        let cleanStopMarker = CleanStopMarker(
            path: layout.cleanStopMarkerPath(writableLayerPath: writablePath)
        )

        let homeDestination = options.userSpec.guestHome
        let plan = GuestMountPlan(
            workspace: workspace,
            homeSource: homePath,
            homeDestination: homeDestination,
            seed: seed
        )
        try plan.validate()
        let mounts = plan.entries.map { entry -> Containerization.Mount in
            switch entry.kind {
            case .workspace:
                return .share(
                    source: entry.source,
                    destination: entry.destination,
                    options: []
                )
            case .home:
                return .block(
                    format: "ext4",
                    source: entry.source,
                    destination: entry.destination,
                    options: []
                )
            case .seed:
                return .share(
                    source: entry.source,
                    destination: entry.destination,
                    options: ["ro"]
                )
            }
        }

        let containerID = layout.containerID(workspaceKey: workspaceKey)
        let bootLogURL = URL(filePath: layout.bootLogPath(workspaceKey: workspaceKey))
        diagnostics.line(
            "workspace \(workspace); image \(image.digest); home \(homePath)"
        )

        return PreparedRuntime(
            containerID: containerID,
            kernel: Kernel(path: URL(filePath: kernelPath), platform: .linuxArm),
            rootfs: rootfs,
            writableLayer: writableLayer,
            initfs: initfs,
            mounts: mounts,
            homeDestination: homeDestination,
            bootLogURL: bootLogURL,
            workspaceKey: workspaceKey,
            cleanStopMarker: cleanStopMarker
        )
    }

    /// Build the VM container around a prepared runtime.
    public static func makeContainer(
        _ prepared: PreparedRuntime,
        options: RunOptions,
        stdin: ReaderStream?,
        stdout: Writer,
        stderr: Writer
    ) throws -> LinuxContainer {
        let vmm = VZVirtualMachineManager(kernel: prepared.kernel, initialFilesystem: prepared.initfs)
        let vm = VMResources(
            cpus: options.cpus,
            memoryInBytes: UInt64(options.memoryMB).mib() + VMResources.guestMemoryOverhead
        )
        let user = guestUser(options.userSpec)

        return try LinuxContainer(
            prepared.containerID,
            rootfs: prepared.rootfs,
            writableLayer: prepared.writableLayer,
            vmm: vmm,
            vm: vm
        ) { config in
            config.hostname = "eggui"
            config.process.arguments = options.command
            config.process.workingDirectory = "/workspace"
            config.process.user = user
            // `LinuxProcessConfiguration` defaults to a single `PATH` entry.
            // `resolved` keeps that exact default when no `--env` is supplied
            // and lets an explicit `PATH` replace it.
            config.process.environmentVariables = GuestEnvironment.resolved(options.env)
            config.process.stdin = stdin
            config.process.stdout = stdout
            config.process.stderr = stderr
            config.cpus = options.cpus
            config.memoryInBytes = UInt64(options.memoryMB).mib()
            config.mounts.append(contentsOf: prepared.mounts)
            config.bootLog = BootLog.file(path: prepared.bootLogURL, append: false)
            if options.network == .nat {
                config.interfaces = [
                    NATInterface(
                        ipv4Address: try CIDRv4("192.168.64.2/24"),
                        ipv4Gateway: try IPv4Address("192.168.64.1")
                    )
                ]
                config.dns = DNS(nameservers: ["1.1.1.1", "8.8.8.8"])
            }
        }
    }

    // MARK: - Artifacts

    /// The base rootfs this workspace attaches.
    ///
    /// The shared image is unpacked once, then cloned per workspace. The clone
    /// exists because the pinned Containerization build removes `ro` from the
    /// rootfs mount before the disk attachment, which makes the attachment
    /// read-write and refuses a second VM on the same file.
    private static func ensureBaseRootfs(
        image: Containerization.Image,
        layout: RuntimeLayout,
        workspaceKey: String,
        sizeMB: Int
    ) async throws -> String {
        let shared = try await sharedBaseRootfs(image: image, layout: layout, sizeMB: sizeMB)
        let clone = layout.baseClonePath(workspaceKey: workspaceKey, imageDigest: image.digest)
        if Ext4Image.isValid(clone) { return clone }

        let lock = try FileLock(
            path: layout.lockPath("base-clone-\(workspaceKey)-\(Digest.token(image.digest))"),
            code: .imageUnpackFailed,
            context: "base clone"
        )
        defer { lock.release() }
        if Ext4Image.isValid(clone) { return clone }

        try createParentDirectory(of: clone)
        try removeIfExists(clone)
        guard clonefile(shared, clone, 0) == 0 else {
            let code = errno
            // A filesystem without clone support keeps the single-VM
            // behaviour rather than refusing to boot at all.
            if code == ENOTSUP || code == EXDEV {
                return shared
            }
            throw RuntimeFailure(
                .imageUnpackFailed,
                "cannot clone base rootfs: \(String(cString: strerror(code)))"
            )
        }
        guard Ext4Image.isValid(clone) else {
            try? removeIfExists(clone)
            return shared
        }
        return clone
    }

    private static func sharedBaseRootfs(
        image: Containerization.Image,
        layout: RuntimeLayout,
        sizeMB: Int
    ) async throws -> String {
        let path = layout.baseRootfsPath(imageDigest: image.digest)
        if Ext4Image.isValid(path) { return path }

        let lock = try FileLock(
            path: layout.lockPath("base-\(Digest.token(image.digest))"),
            code: .imageUnpackFailed,
            context: "base rootfs"
        )
        defer { lock.release() }
        if Ext4Image.isValid(path) { return path }

        try createParentDirectory(of: path)
        try removeIfExists(path)
        let temporary = temporaryPath(for: path)
        do {
            let unpacker = EXT4Unpacker(capacityInBytes: UInt64(sizeMB).mib())
            _ = try await unpacker.unpack(image, for: .current, at: URL(filePath: temporary))
            try install(temporary, at: path, code: .imageUnpackFailed, context: "base rootfs")
        } catch let failure as RuntimeFailure {
            try? removeIfExists(temporary)
            throw failure
        } catch {
            try? removeIfExists(temporary)
            throw RuntimeFailure(.imageUnpackFailed, "cannot unpack \(image.reference): \(error)")
        }
        return path
    }

    private static func prepareInitfs(
        options: RunOptions,
        store: ImageStore,
        layout: RuntimeLayout
    ) async throws -> Containerization.Mount {
        // An absolute path is a prebuilt initfs image (development/local mode).
        if options.initfs.hasPrefix("/") {
            let path = try PathGuard.canonicalReadableFile(options.initfs, role: "initfs")
            guard Ext4Image.isValid(path) else {
                throw RuntimeFailure(.imageUnpackFailed, "initfs is not an ext4 image: \(path)")
            }
            return .block(format: "ext4", source: path, destination: "/", options: ["ro"])
        }

        let image: Containerization.Image
        do {
            image = try await store.get(reference: options.initfs, pull: true)
        } catch {
            throw RuntimeFailure(.imagePullFailed, "cannot pull initfs \(options.initfs): \(error)")
        }
        if let pinned = options.initfsDigest {
            try Digest.verify(expected: pinned, actual: image.digest, context: "initfs \(options.initfs)")
        }
        if let referencePin = Digest.pinnedDigest(inReference: options.initfs) {
            try Digest.verify(
                expected: referencePin,
                actual: image.digest,
                context: "initfs \(options.initfs)"
            )
        }

        let path = layout.initfsPath(initfsDigest: image.digest)
        if !Ext4Image.isValid(path) {
            let lock = try FileLock(
                path: layout.lockPath("initfs-\(Digest.token(image.digest))"),
                code: .imageUnpackFailed,
                context: "initfs"
            )
            defer { lock.release() }
            if !Ext4Image.isValid(path) {
                try createParentDirectory(of: path)
                try removeIfExists(path)
                let temporary = temporaryPath(for: path)
                do {
                    let initImage = InitImage(image: image)
                    _ = try await initImage.initBlock(at: URL(filePath: temporary), for: SystemPlatform.linuxArm)
                    try install(temporary, at: path, code: .imageUnpackFailed, context: "initfs")
                } catch let failure as RuntimeFailure {
                    try? removeIfExists(temporary)
                    throw failure
                } catch {
                    try? removeIfExists(temporary)
                    throw RuntimeFailure(.imageUnpackFailed, "cannot unpack initfs: \(error)")
                }
            }
        }
        return .block(format: "ext4", source: path, destination: "/", options: ["ro"])
    }

    /// Create a home image once. An existing image is never reformatted: if it
    /// exists but is not ext4, the helper refuses rather than destroying state.
    private static func ensureHome(
        path: String,
        sizeMB: Int,
        identity: (uid: UInt32, gid: UInt32)?,
        namedUserWritable: Bool,
        layout: RuntimeLayout
    ) throws {
        if FileManager.default.fileExists(atPath: path) {
            guard Ext4Image.isValid(path) else {
                throw RuntimeFailure(.homeFailed, "existing home is not an ext4 image: \(path)")
            }
            return
        }

        let key = String(Digest.sha256Hex(Data(path.utf8)).prefix(16))
        let lock = try FileLock(
            path: layout.lockPath("home-\(key)"),
            code: .homeFailed,
            context: "home image"
        )
        defer { lock.release() }
        if FileManager.default.fileExists(atPath: path) {
            guard Ext4Image.isValid(path) else {
                throw RuntimeFailure(.homeFailed, "existing home is not an ext4 image: \(path)")
            }
            return
        }

        let temporary = temporaryPath(for: path)
        do {
            let formatter = try makeFormatter(temporary, sizeMB: sizeMB)
            if let identity {
                try formatter.create(
                    path: FilePath("/"),
                    mode: EXT4.Inode.Mode(EXT4.FileModeFlag.S_IFDIR, 0o755),
                    uid: identity.uid,
                    gid: identity.gid
                )
            } else if namedUserWritable {
                // A named user's uid is resolved inside the image, which the
                // helper has not booted yet. Make a fresh home writable so the
                // resolved user can create its state; the VM is the boundary.
                try formatter.create(
                    path: FilePath("/"),
                    mode: EXT4.Inode.Mode(EXT4.FileModeFlag.S_IFDIR, 0o777)
                )
            }
            try formatter.close()
            try install(temporary, at: path, code: .homeFailed, context: "home image")
        } catch let failure as RuntimeFailure {
            try? removeIfExists(temporary)
            throw failure
        } catch {
            try? removeIfExists(temporary)
            throw RuntimeFailure(.homeFailed, "cannot create home image \(path): \(error)")
        }
    }

    /// Create the per-workspace writable layer, or reuse the previous one.
    ///
    /// A layer is reusable only when it is a valid ext4 image **and** the last
    /// run recorded an orderly stop. The marker is consumed here, before the
    /// layer is handed to the boot: from that point the layer is unproven
    /// until `Runner` records a new orderly stop, so a forced stop, a crash or
    /// a restart cannot resurrect the previous proof and boot a dirty ext4.
    static func ensureWritableLayer(
        layout: RuntimeLayout,
        workspaceKey: String,
        imageDigest: String,
        sizeMB: Int
    ) throws -> String {
        let path = layout.writableLayerPath(workspaceKey: workspaceKey, imageDigest: imageDigest)
        let marker = CleanStopMarker(path: layout.cleanStopMarkerPath(writableLayerPath: path))
        if try claimExisting(path: path, marker: marker) { return path }

        let lock = try FileLock(
            path: layout.lockPath("writable-\(workspaceKey)-\(Digest.shortToken(imageDigest))"),
            code: .homeFailed,
            context: "writable layer"
        )
        defer { lock.release() }
        if try claimExisting(path: path, marker: marker) { return path }

        try createParentDirectory(of: path)
        // A layer that cannot be proven clean is discarded. Any leftover
        // marker belongs to that layer and must not survive the reformat.
        try marker.clear()
        try removeIfExists(path)
        let temporary = temporaryPath(for: path)
        do {
            let formatter = try makeFormatter(temporary, sizeMB: sizeMB)
            try formatter.close()
            try install(temporary, at: path, code: .homeFailed, context: "writable layer")
        } catch let failure as RuntimeFailure {
            try? removeIfExists(temporary)
            throw failure
        } catch {
            try? removeIfExists(temporary)
            throw RuntimeFailure(.homeFailed, "cannot create writable layer \(path): \(error)")
        }
        // A freshly formatted layer has never booted, so it is unproven by
        // construction: no marker.
        return path
    }

    /// Reuse `path` only when it is a valid ext4 image with a recorded clean
    /// stop. Returns `false` (leaving the file alone) when it must be
    /// recreated. The marker is removed on reuse, making it single-use.
    private static func claimExisting(path: String, marker: CleanStopMarker) throws -> Bool {
        guard Ext4Image.isValid(path), marker.isWritten else { return false }
        try marker.clear()
        return true
    }

    // MARK: - Internals

    /// Formatter for the helper's persistent, dirty-prone images.
    ///
    /// A VM that is force-stopped cannot flush its page cache, so the
    /// filesystem on the block device is left unclean. JBD2 replays the
    /// journal on the next mount, which turns that into a recoverable mount
    /// instead of `__ext4_new_inode: doubly allocated?` and `I/O error`s
    /// during guest setup. The read-only base rootfs and initfs are shared,
    /// never written by a guest and deliberately stay journal-less.
    ///
    /// `minDiskSize` remains the usable capacity: Containerization sizes the
    /// default journal from the filesystem (1/64th, with a 4 MiB floor) and
    /// adds those blocks on top of this value.
    static func makeFormatter(_ temporary: String, sizeMB: Int) throws -> EXT4.Formatter {
        try EXT4.Formatter(
            FilePath(temporary),
            minDiskSize: UInt64(sizeMB).mib(),
            journal: .init(defaultMode: .ordered)
        )
    }

    private static func guestUser(_ spec: UserSpec) -> ContainerizationOCI.User {
        if let uid = spec.numericUID {
            return ContainerizationOCI.User(uid: uid, gid: spec.numericGID ?? uid)
        }
        return ContainerizationOCI.User(username: spec.name ?? "root")
    }

    private static func temporaryPath(for destination: String) -> String {
        "\(destination).tmp-\(getpid())-\(UUID().uuidString)"
    }

    private static func createParentDirectory(of path: String) throws {
        let parent = (path as NSString).deletingLastPathComponent
        do {
            try FileManager.default.createDirectory(
                atPath: parent,
                withIntermediateDirectories: true,
                attributes: [.posixPermissions: 0o755]
            )
        } catch {
            throw RuntimeFailure(.runtimeFailed, "cannot create \(parent): \(error.localizedDescription)")
        }
    }

    private static func removeIfExists(_ path: String) throws {
        if FileManager.default.fileExists(atPath: path) {
            do {
                try FileManager.default.removeItem(atPath: path)
            } catch {
                throw RuntimeFailure(.runtimeFailed, "cannot remove \(path): \(error.localizedDescription)")
            }
        }
    }

    private static func install(
        _ temporary: String,
        at destination: String,
        code: RuntimeErrorCode,
        context: String
    ) throws {
        let manager = FileManager.default
        if manager.fileExists(atPath: destination) {
            try? manager.removeItem(atPath: temporary)
            return
        }
        do {
            try manager.moveItem(atPath: temporary, toPath: destination)
        } catch {
            try? manager.removeItem(atPath: temporary)
            throw RuntimeFailure(code, "cannot install \(context): \(error)")
        }
    }
}
