// swift-tools-version:6.3
// sarphat-mlx-server: resident Howard (Qwen3-TTS) on MLX for Apple silicon.
// Built by scripts/build_mlx_server.sh; see Sources/sarphat-mlx-server/main.swift.

import PackageDescription

let package = Package(
    name: "sarphat-mlx-server",
    platforms: [.macOS(.v14)],
    dependencies: [
        // Pinned: the Qwen3-TTS port is young; bump deliberately and re-listen.
        .package(url: "https://github.com/Blaizzy/mlx-audio-swift.git", revision: "c7755e2504181a771941bb6f9f26ea79b3cdfce3"),
    ],
    targets: [
        .executableTarget(
            name: "sarphat-mlx-server",
            dependencies: [
                .product(name: "MLXAudioCore", package: "mlx-audio-swift"),
                .product(name: "MLXAudioTTS", package: "mlx-audio-swift"),
            ],
            path: "Sources/sarphat-mlx-server",
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
    ]
)
