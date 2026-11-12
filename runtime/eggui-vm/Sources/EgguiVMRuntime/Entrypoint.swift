import Darwin
import Foundation

/// CLI entrypoint shared by the executable and tests.
public enum EgguiVM {
    /// Run one invocation and return the process exit code.
    ///
    /// Only `version`, `probe`, `help` and the guest's own stdout may write to
    /// stdout. Everything else goes to stderr.
    public static func run(arguments: [String], outputFD: Int32 = STDOUT_FILENO) async -> Int32 {
        let diagnostics = Diagnostics.standard
        do {
            let command = try CLI.parse(arguments)
            switch command {
            case .help:
                write("\(CLI.helpText)\n", to: outputFD)
                return 0

            case .version(let json):
                let report = VersionReport.current
                if json {
                    writeJSON(report, to: outputFD)
                } else {
                    write(
                        """
                        eggui-vm \(report.helperVersion)
                        containerization: \(report.containerizationCommit)
                        build target: \(report.buildTarget)
                        manifest format: \(report.manifestFormatVersion)
                        host architecture: \(report.hostArch)

                        """,
                        to: outputFD
                    )
                }
                return 0

            case .probe(let options):
                let report = await Probe.evaluate(options)
                if options.json {
                    writeJSON(report, to: outputFD)
                } else {
                    write(humanProbe(report), to: outputFD)
                }
                return 0

            case .run(let options):
                return try await Runner.run(options, diagnostics: diagnostics)
            }
        } catch let failure as RuntimeFailure {
            diagnostics.failure(failure)
            return failure.code.exitCode
        } catch {
            let failure = RuntimeFailure(.runtimeFailed, "\(error)")
            diagnostics.failure(failure)
            return failure.code.exitCode
        }
    }

    private static func humanProbe(_ report: ProbeReport) -> String {
        var lines = [
            "eggui-vm probe: \(report.ok ? "ok" : "failed")",
            "host architecture: \(report.hostArch)",
            "os version: \(report.osVersion)",
            "virtualization supported: \(report.virtualizationSupported)",
            "virtualization entitlement: \(report.entitlementPresent)",
            "kernel present: \(report.kernelPresent)",
            "initfs present: \(report.initfsPresent)",
            "image store usable: \(report.imageStoreOK)",
            "helper version: \(report.helperVersion)",
            "containerization commit: \(report.containerizationCommit)",
        ]
        for issue in report.errors {
            lines.append("error: \(issue.code): \(issue.message)")
        }
        return lines.joined(separator: "\n") + "\n"
    }

    private static func writeJSON<T: Encodable>(_ value: T, to fd: Int32) {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
        guard let data = try? encoder.encode(value) else {
            write("eggui-vm: runtime_failed: cannot encode output\n", to: STDERR_FILENO)
            return
        }
        write(data + Data("\n".utf8), to: fd)
    }

    private static func write(_ text: String, to fd: Int32) {
        write(Data(text.utf8), to: fd)
    }

    private static func write(_ data: Data, to fd: Int32) {
        FileDescriptorFlags.suppressSIGPIPE(fd)
        data.withUnsafeBytes { (raw: UnsafeRawBufferPointer) in
            guard let base = raw.baseAddress else { return }
            var offset = 0
            while offset < raw.count {
                let written = Darwin.write(fd, base.advanced(by: offset), raw.count - offset)
                if written > 0 {
                    offset += written
                    continue
                }
                if written < 0 && errno == EINTR {
                    continue
                }
                return
            }
        }
    }
}
