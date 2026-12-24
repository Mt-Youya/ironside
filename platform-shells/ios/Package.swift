// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "IronsideShell",
    platforms: [.iOS(.v16)],
    products: [
        .library(name: "IronsideShell", targets: ["IronsideShell"])
    ],
    targets: [
        .target(
            name: "CIronsideBridge",
            path: ".",
            sources: [],
            publicHeadersPath: "."
        ),
        .target(
            name: "IronsideShell",
            dependencies: ["CIronsideBridge"],
            path: ".",
            exclude: ["README.md", "IronsideBridge.h", "Package.swift", "App", "project.yml", "build", "IronsideDemoApp.xcodeproj"],
            sources: ["IronsideViewController.swift", "IronsideAccessibility.swift"]
        )
    ]
)
