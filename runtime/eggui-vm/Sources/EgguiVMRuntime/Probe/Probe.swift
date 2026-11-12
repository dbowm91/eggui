import Containerization
import Darwin
import Foundation
import Security
import Virtualization

/// One probe diagnostic. `code` is a stable `RuntimeErrorCode` raw value.
public struct ProbeIssue: Codable, Sendable, Equatable {
    public let code: String
    public let message: String

    public init(code: String, message: String) {
        self.code = code
        self.message = message
    }
}

/// Machine-readable `eggui-vm probe --json` result.
public struct ProbeReport: Codable, Sendable, Equatable {
    public let ok: Bool
    public let hostArch: String
    public let osVersion: String
    public let virtualizationSupported: Bool
    public let entitlementPresent: Bool
    public let kernelPresent: Bool
    public let initfsPresent: Bool
    public let imageStoreOK: Bool
    public let helperVersion: String
    public let containerizationCommit: String
    public let errors: [ProbeIssue]

    enum CodingKeys: String, CodingKey {
        case ok
        case hostArch = "host_arch"
        case osVersion = "os_version"
        case virtualizationSupported = "virtualization_supported"
        case entitlementPresent = "entitlement_present"
        case kernelPresent = "kernel_present"
        case initfsPresent = "initfs_present"
        case imageStoreOK = "image_store_ok"
        case helperVersion = "helper_version"
        case containerizationCommit = "containerization_commit"
        case errors
    }
}

/// Host and on-disk capability checks.
public enum Probe {
    public static let virtualizationEntitlement = "com.apple.security.virtualization"

    public static func evaluate(_ options: ProbeOptions) async -> ProbeReport {
        var issues: [ProbeIssue] = []

        let architecture = BuildInfo.hostArchitecture
        let osVersion = ProcessInfo.processInfo.operatingSystemVersion
        let virtualization = VZVirtualMachine.isSupported
        let entitled = hasVirtualizationEntitlement()

        if architecture != "arm64" {
            issues.append(
                ProbeIssue(
                    code: RuntimeErrorCode.unsupportedHost.rawValue,
                    message: "Apple silicon is required; host architecture is \(architecture)"
                )
            )
        }
        if osVersion.majorVersion < 26 {
            issues.append(
                ProbeIssue(
                    code: RuntimeErrorCode.unsupportedHost.rawValue,
                    message: "macOS 26 or newer is required; host reports \(BuildInfo.hostOSVersion)"
                )
            )
        }
        if !virtualization {
            issues.append(
                ProbeIssue(
                    code: RuntimeErrorCode.unsupportedHost.rawValue,
                    message: "Virtualization.framework reports no VM support"
                )
            )
        }
        if !entitled {
            issues.append(
                ProbeIssue(
                    code: RuntimeErrorCode.entitlementMissing.rawValue,
                    message: "helper is not signed with \(virtualizationEntitlement)"
                )
            )
        }

        var manifest: RuntimeManifest?
        if let path = options.manifest {
            do {
                manifest = try ManifestLoader.load(path: path)
            } catch let failure as RuntimeFailure {
                issues.append(ProbeIssue(code: failure.code.rawValue, message: failure.message))
            } catch {
                issues.append(
                    ProbeIssue(
                        code: RuntimeErrorCode.manifestInvalid.rawValue,
                        message: "manifest could not be loaded: \(error)"
                    )
                )
            }
        }

        var kernelPresent = false
        var kernelPath: String?
        if let kernel = options.kernel {
            do {
                let canonical = try PathGuard.canonicalReadableFile(kernel, role: "kernel")
                kernelPresent = true
                kernelPath = canonical
            } catch let failure as RuntimeFailure {
                issues.append(ProbeIssue(code: failure.code.rawValue, message: failure.message))
            } catch {
                issues.append(
                    ProbeIssue(
                        code: RuntimeErrorCode.pathRejected.rawValue,
                        message: "kernel could not be validated: \(error)"
                    )
                )
            }
        }

        var store: ImageStore?
        var imageStoreOK = false
        if let rawStore = options.imageStore {
            do {
                let root = try PathGuard.prepareDirectory(rawStore, role: "image store")
                store = try ImageStore(path: URL(filePath: root))
                imageStoreOK = true
            } catch let failure as RuntimeFailure {
                issues.append(ProbeIssue(code: failure.code.rawValue, message: failure.message))
            } catch {
                issues.append(
                    ProbeIssue(
                        code: RuntimeErrorCode.imagePullFailed.rawValue,
                        message: "image store is not usable: \(error)"
                    )
                )
            }
        }

        var initfsPresent = false
        var initfsPath: String?
        if let initfs = options.initfs {
            if initfs.hasPrefix("/") {
                do {
                    let canonical = try PathGuard.canonicalReadableFile(initfs, role: "initfs")
                    if Ext4Image.isValid(canonical) {
                        initfsPresent = true
                        initfsPath = canonical
                    } else {
                        issues.append(
                            ProbeIssue(
                                code: RuntimeErrorCode.imageUnpackFailed.rawValue,
                                message: "initfs is not an ext4 image: \(canonical)"
                            )
                        )
                    }
                } catch let failure as RuntimeFailure {
                    issues.append(ProbeIssue(code: failure.code.rawValue, message: failure.message))
                } catch {
                    issues.append(
                        ProbeIssue(
                            code: RuntimeErrorCode.pathRejected.rawValue,
                            message: "initfs could not be validated: \(error)"
                        )
                    )
                }
            } else if let store {
                do {
                    _ = try await store.get(reference: initfs)
                    initfsPresent = true
                } catch {
                    issues.append(
                        ProbeIssue(
                            code: RuntimeErrorCode.imagePullFailed.rawValue,
                            message: "initfs reference is not in the image store: \(initfs)"
                        )
                    )
                }
            } else {
                issues.append(
                    ProbeIssue(
                        code: RuntimeErrorCode.imagePullFailed.rawValue,
                        message: "cannot verify initfs reference without --image-store"
                    )
                )
            }
        }

        if let manifest {
            verifyPinnedFile(
                manifest.kernel,
                path: kernelPath,
                name: "kernel",
                issues: &issues
            )
            verifyPinnedFile(
                manifest.initfs,
                path: initfsPath,
                name: "initfs",
                issues: &issues
            )
        }

        return ProbeReport(
            ok: issues.isEmpty,
            hostArch: architecture,
            osVersion: BuildInfo.hostOSVersion,
            virtualizationSupported: virtualization,
            entitlementPresent: entitled,
            kernelPresent: kernelPresent,
            initfsPresent: initfsPresent,
            imageStoreOK: imageStoreOK,
            helperVersion: BuildInfo.helperVersion,
            containerizationCommit: BuildInfo.containerizationCommit,
            errors: issues
        )
    }

    /// True when this process carries a Boolean
    /// `com.apple.security.virtualization` entitlement.
    public static func hasVirtualizationEntitlement() -> Bool {
        guard let task = SecTaskCreateFromSelf(nil) else { return false }
        guard
            let value = SecTaskCopyValueForEntitlement(
                task,
                virtualizationEntitlement as CFString,
                nil
            )
        else {
            return false
        }
        guard CFGetTypeID(value) == CFBooleanGetTypeID() else { return false }
        return CFBooleanGetValue(unsafeDowncast(value, to: CFBoolean.self))
    }

    private static func verifyPinnedFile(
        _ pin: ArtifactPin,
        path: String?,
        name: String,
        issues: inout [ProbeIssue]
    ) {
        guard let path else { return }
        do {
            let actual = try Digest.sha256File(path)
            guard let expected = Digest.normalized(pin.sha256) else {
                issues.append(
                    ProbeIssue(
                        code: RuntimeErrorCode.manifestInvalid.rawValue,
                        message: "manifest \(name).sha256 is not a sha256 digest"
                    )
                )
                return
            }
            if "sha256:\(actual)" != expected {
                issues.append(
                    ProbeIssue(
                        code: RuntimeErrorCode.digestMismatch.rawValue,
                        message: "\(name) digest mismatch: expected \(expected), received sha256:\(actual)"
                    )
                )
            }
        } catch let failure as RuntimeFailure {
            issues.append(ProbeIssue(code: failure.code.rawValue, message: failure.message))
        } catch {
            issues.append(
                ProbeIssue(
                    code: RuntimeErrorCode.runtimeFailed.rawValue,
                    message: "cannot hash \(name): \(error)"
                )
            )
        }
    }
}

/// `eggui-vm version --json` result.
public struct VersionReport: Codable, Sendable, Equatable {
    public let helperVersion: String
    public let containerizationCommit: String
    public let buildTarget: String
    public let manifestFormatVersion: Int
    public let hostArch: String

    enum CodingKeys: String, CodingKey {
        case helperVersion = "helper_version"
        case containerizationCommit = "containerization_commit"
        case buildTarget = "build_target"
        case manifestFormatVersion = "manifest_format_version"
        case hostArch = "host_arch"
    }

    public static var current: VersionReport {
        VersionReport(
            helperVersion: BuildInfo.helperVersion,
            containerizationCommit: BuildInfo.containerizationCommit,
            buildTarget: BuildInfo.buildTarget,
            manifestFormatVersion: BuildInfo.manifestFormatVersion,
            hostArch: BuildInfo.hostArchitecture
        )
    }
}
