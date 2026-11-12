// swift-tools-version: 6.2
import PackageDescription

// EggUI's own per-workspace VM helper. See plans/implementation/coding/001.
// Containerization is pinned by revision; upgrades are deliberate and tested.
//
// This host has Command Line Tools only: the toolchain ships neither XCTest nor
// the Swift Testing runtime. Tests therefore use Swift Testing as a pinned
// package dependency. `_TestingInterop` is the small C shim it autolinks
// against; a full Xcode toolchain provides the same library. The shim is used
// only by the test target.
let package = Package(
    name: "eggui-vm",
    platforms: [.macOS("26.0")],
    products: [
        .executable(name: "eggui-vm", targets: ["eggui-vm"]),
        .library(name: "EgguiVMRuntime", targets: ["EgguiVMRuntime"]),
        // Test-only: satisfies Swift Testing's autolink of `lib_TestingInterop`
        // when the toolchain does not provide it.
        .library(name: "_TestingInterop", type: .static, targets: ["_TestingInterop"]),
    ],
    dependencies: [
        .package(
            url: "https://github.com/apple/containerization.git",
            revision: "7723232d1832e059f2a092bc3377f844ec7b3803"
        ),
        // FilePath is part of EXT4.Formatter's public API.
        .package(url: "https://github.com/apple/swift-system.git", exact: "1.8.1"),
        .package(url: "https://github.com/swiftlang/swift-testing.git", exact: "6.3.2"),
    ],
    targets: [
        .executableTarget(
            name: "eggui-vm",
            dependencies: ["EgguiVMRuntime"]
        ),
        .target(
            name: "EgguiVMRuntime",
            dependencies: [
                .product(name: "Containerization", package: "containerization"),
                .product(name: "ContainerizationEXT4", package: "containerization"),
                .product(name: "ContainerizationOCI", package: "containerization"),
                .product(name: "ContainerizationExtras", package: "containerization"),
                .product(name: "ContainerizationOS", package: "containerization"),
                .product(name: "SystemPackage", package: "swift-system"),
            ]
        ),
        // Provides the two `_TestingInterop` entry points Swift Testing
        // autolinks against. Test-only.
        .target(
            name: "_TestingInterop",
            path: "Sources/TestingInteropShim",
            publicHeadersPath: "include"
        ),
        .testTarget(
            name: "EgguiVMRuntimeTests",
            dependencies: [
                "EgguiVMRuntime",
                "_TestingInterop",
                .product(name: "Testing", package: "swift-testing"),
                .product(name: "ContainerizationEXT4", package: "containerization"),
                .product(name: "SystemPackage", package: "swift-system"),
            ]
        ),
    ]
)
