#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
# All native dependencies must inherit the application's minimum OS from their first build.
export IPHONEOS_DEPLOYMENT_TARGET=27.0
export MACOSX_DEPLOYMENT_TARGET=27.0
mkdir -p Generated/RustHeaders/CSuwop
# Namespace the module map: LiteRT also installs headers into Products/include.
cp Sources/CSuwop/include/module.modulemap Sources/CSuwop/include/suwop.h Generated/RustHeaders/CSuwop/

if [[ "${1:-}" == "--simulator" || "${1:-}" == "--simulator-release" ]]; then
    # VRT needs only the current Apple Silicon simulator slice; retain Cargo's build cache.
    export SDKROOT
    SDKROOT="$(xcrun --sdk iphonesimulator --show-sdk-path)"
    PROFILE=debug
    FLAGS=(--locked)
    if [[ "$1" == "--simulator-release" ]]; then
        # The opt-in gallery benchmark uses cached dependencies and a preinstalled target.
        PROFILE=release
        FLAGS+=(--release --offline)
    else
        rustup target add aarch64-apple-ios-sim
    fi
    cargo build -p suwop-ffi --target aarch64-apple-ios-sim "${FLAGS[@]}"
    rm -rf Generated/RustCore.xcframework
    xcodebuild -create-xcframework -library "target/aarch64-apple-ios-sim/$PROFILE/libsuwop_ffi.a" \
        -headers Generated/RustHeaders -output Generated/RustCore.xcframework
    exit 0
fi
if [[ "${1:-}" == "--host" ]]; then
    export SDKROOT
    SDKROOT="$(xcrun --sdk macosx --show-sdk-path)"
    cargo build --locked -p suwop-ffi
    rm -rf Generated/RustCore.xcframework
    xcodebuild -create-xcframework -library target/debug/libsuwop_ffi.a \
        -headers Generated/RustHeaders -output Generated/RustCore.xcframework
    exit 0
fi
TARGETS=(aarch64-apple-darwin aarch64-apple-ios aarch64-apple-ios-sim)
build_slice() {
    local triple="$1" SDK
    rustup target add "$triple"
    case "$triple" in
        *-apple-darwin) SDK=macosx ;;
        aarch64-apple-ios) SDK=iphoneos ;;
        *) SDK=iphonesimulator ;;
    esac
    export SDKROOT
    SDKROOT="$(xcrun --sdk "$SDK" --show-sdk-path)"
    cargo build --locked --release -p suwop-ffi --target "$triple"
    retain_slice "$triple"
}
retain_slice() {
    local triple="$1"
    # Retain finished slices while optionally reclaiming large release object caches.
    mkdir -p "Generated/RustSlices/$triple"
    cp "target/$triple/release/libsuwop_ffi.a" "Generated/RustSlices/$triple/libsuwop_ffi.a"
    if [[ "${SUWOP_CLEAN_CHECK:-0}" == "1" ]]; then
        # Only this completed, retained slice's generated objects; keep host/test caches.
        rm -rf -- "target/$triple/release"
    fi
}
case "${1:-}" in
    --slice)
        [[ "$#" == 2 ]] || { echo "Expected one Apple target" >&2; exit 1; }
        case "$2" in
            aarch64-apple-darwin|aarch64-apple-ios|aarch64-apple-ios-sim) ;;
            *) echo "Unsupported Apple target: $2" >&2; exit 1 ;;
        esac
        build_slice "$2"
        uv run --no-project python -m scripts.apple.apple_slices stamp "$2"
        exit 0
        ;;
    --slices)
        [[ "$#" == 1 ]] || exit 1
        rustup target add "${TARGETS[@]}"
        FLAGS=(--locked --release -p suwop-ffi)
        for triple in "${TARGETS[@]}"; do FLAGS+=(--target "$triple"); done
        # With three targets, Rust and native compiler helpers select each target's Apple SDK.
        env -u SDKROOT cargo build "${FLAGS[@]}"
        for triple in "${TARGETS[@]}"; do
            retain_slice "$triple"
            uv run --no-project python -m scripts.apple.apple_slices stamp "$triple"
        done
        if [[ -n "${SUWOP_APPLE_SDK_IDENTITY:-}" ]]; then
            env -u SDKROOT uv run --no-project python -m scripts.apple.apple_slices record-build \
                "$SUWOP_APPLE_SDK_IDENTITY"
        fi
        exit 0
        ;;
    --package)
        [[ "$#" == 1 ]] || exit 1
        # Require all three ARM64 slices from this exact clean checkout before replacing output.
        uv run --no-project python -m scripts.apple.apple_slices verify
        ;;
    --package-reuse)
        [[ "$#" == 2 ]] || exit 1
        env -u SDKROOT uv run --no-project python -m scripts.apple.apple_slices verify-equivalent \
            "$2" "${SUWOP_APPLE_SDK_IDENTITY:?Missing Apple SDK fingerprint}"
        ;;
    --release-input-key)
        [[ "$#" == 1 ]] || exit 1
        env -u SDKROOT uv run --no-project python -m scripts.apple.apple_slices build-key \
            "${SUWOP_APPLE_SDK_IDENTITY:?Missing Apple SDK fingerprint}"
        exit 0
        ;;
    --restore-release-slices)
        [[ "$#" == 2 ]] || exit 1
        env -u SDKROOT uv run --no-project python -m scripts.apple.restore_apple_slices "$2"
        exit 0
        ;;
    "")
        for triple in "${TARGETS[@]}"; do build_slice "$triple"; done
        ;;
    *) echo "Unknown build mode: $1" >&2; exit 1 ;;
esac
rm -rf Generated/RustCore.xcframework
xcodebuild -create-xcframework \
    -library Generated/RustSlices/aarch64-apple-darwin/libsuwop_ffi.a -headers Generated/RustHeaders \
    -library Generated/RustSlices/aarch64-apple-ios-sim/libsuwop_ffi.a -headers Generated/RustHeaders \
    -library Generated/RustSlices/aarch64-apple-ios/libsuwop_ffi.a -headers Generated/RustHeaders \
    -output Generated/RustCore.xcframework
