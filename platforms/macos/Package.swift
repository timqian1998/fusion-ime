// swift-tools-version: 6.0
import Foundation
import PackageDescription

let targetDirectory = ProcessInfo.processInfo.environment["CARGO_TARGET_DIR"]
    ?? FileManager.default.homeDirectoryForCurrentUser
        .appendingPathComponent("Library/Caches/fusion-ime/target").path
let rustLibrary = URL(fileURLWithPath: targetDirectory)
    .appendingPathComponent("release/libfusion_ffi.a").path

let package = Package(
    name: "FusionIME",
    platforms: [.macOS(.v13)],
    products: [
        .library(name: "FusionKit", targets: ["FusionKit"]),
        .executable(name: "fusion-imk", targets: ["FusionInputMethod"]),
    ],
    targets: [
        .systemLibrary(name: "CFusionIME", path: "cfusionime"),
        .target(
            name: "FusionKit",
            dependencies: ["CFusionIME"],
            path: "fusionkit",
            linkerSettings: [.unsafeFlags([rustLibrary])]
        ),
        .executableTarget(
            name: "FusionInputMethod",
            dependencies: ["FusionKit"],
            path: "inputmethod",
            linkerSettings: [.linkedFramework("InputMethodKit"), .linkedFramework("Carbon")]
        ),
        .testTarget(name: "FusionKitTests", dependencies: ["FusionKit", "FusionInputMethod"], path: "tests"),
    ],
    swiftLanguageModes: [.v5]
)
