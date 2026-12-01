// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "allblue_ble",
    platforms: [
        .iOS(.v13),
        .macOS(.v12),
    ],
    products: [
        .library(
            name: "allblue-ble",
            targets: ["ALLBlue"]
        ),
    ],
    targets: [
        .binaryTarget(
            name: "ALLBlue",
            path: "Frameworks/ALLBlue.xcframework"
        ),
    ]
)
