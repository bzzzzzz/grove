// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "Grove",
    platforms: [.macOS(.v14)],
    targets: [
        .target(name: "GroveCore"),
        .target(name: "GroveTools", dependencies: ["GroveCore"]),
        .executableTarget(name: "Grove", dependencies: ["GroveCore", "GroveTools"]),
        .testTarget(name: "GroveCoreTests", dependencies: ["GroveCore", "GroveTools"]),
    ]
)
