// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "FusionIOS",
    platforms: [.macOS(.v13), .iOS(.v17)],
    dependencies: [.package(path: "../macos")],
    targets: [
        .target(
            name: "KeyboardKit",
            dependencies: [.product(name: "FusionKit", package: "macos")],
            path: "keyboardkit"
        ),
        .executableTarget(name: "m14-reference", dependencies: ["KeyboardKit"], path: "reference"),
        .testTarget(
            name: "KeyboardKitTests",
            dependencies: ["KeyboardKit", .product(name: "FusionKit", package: "macos")],
            path: "tests"
        ),
    ],
    swiftLanguageModes: [.v5]
)
