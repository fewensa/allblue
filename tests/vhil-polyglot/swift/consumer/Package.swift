// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "SerialSmoke",
    dependencies: [.package(path: "../../../../swift")],
    targets: [.executableTarget(name: "Smoke", dependencies: [
        .product(name: "ALLBlue", package: "swift"),
        .product(name: "ALLBlueHid", package: "swift")
    ])]
)
