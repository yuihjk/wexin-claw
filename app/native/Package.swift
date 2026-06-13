// swift-tools-version: 5.9

import PackageDescription

let package = Package(
    name: "XClawApp",
    platforms: [
        .macOS(.v13)
    ],
    products: [
        .executable(name: "XClawApp", targets: ["XClawApp"])
    ],
    targets: [
        .executableTarget(
            name: "XClawApp",
            path: "Sources/XClawApp",
            resources: [
                .process("Resources")
            ]
        )
    ]
)
