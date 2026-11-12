// swift-tools-version: 6.2
import PackageDescription

// Single-purpose OCI importer for the Coding 006 rootfs.
//
// Containerization is pinned by revision, exactly as runtime/eggui-vm pins it,
// so the importer and the VM helper agree on ImageStore layout and on
// `InitImage.create`. Package.resolved carries the resolved graph.
let package = Package(
    name: "coding-image-import",
    platforms: [.macOS("26.0")],
    dependencies: [
        .package(
            url: "https://github.com/apple/containerization.git",
            revision: "7723232d1832e059f2a092bc3377f844ec7b3803"
        )
    ],
    targets: [
        .executableTarget(
            name: "mkimage",
            dependencies: [
                .product(name: "Containerization", package: "containerization"),
                .product(name: "ContainerizationOCI", package: "containerization"),
            ]
        )
    ]
)
