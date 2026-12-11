#!/usr/bin/env bash
# Build VRT and PhotoKit test products once for every simulator lane.
# Lanes run them with test-without-building -xctestrun and never rebuild.
set -euo pipefail
cd "$(dirname "$0")/../.."
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
if command -v mise > /dev/null; then PATH="$(mise bin-paths | tr '\n' ':')$PATH"; fi
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
export CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}"
export CARGO_PROFILE_DEV_DEBUG="${CARGO_PROFILE_DEV_DEBUG:-0}"
OUTPUT="${1:?Usage: simulator-products.sh OUTPUT_DIR}"
if [[ "$(uname -s)" != Darwin || "$(uname -m)" != arm64 ]]; then
    echo 'Simulator products require an Apple Silicon Mac.' >&2
    exit 1
fi
config() { uv run --no-project python -m scripts.vrt.vrt config "$1"; }
if [[ "$(xcodebuild -version)" != "$(printf 'Xcode %s\nBuild version %s' "$(config xcode)" "$(config xcode_build)")" ]]; then
    echo 'Select the Xcode pinned in VRT/environment.json with DEVELOPER_DIR.' >&2
    exit 1
fi
SOURCE_IDENTITY="$(uv run --no-project python -m scripts.apple.simulator_products identity)"
# The pinned device is only a build destination here; it is never booted.
UDID="$(xcrun simctl list --json | uv run --no-project python -m scripts.vrt.vrt device)"
if [[ -z "$UDID" ]]; then
    UDID="$(xcrun simctl create "$(uv run --no-project python -m scripts.vrt.vrt name)" "$(config device)" "$(config runtime)")"
fi
if [[ "${SUWOP_SIMULATOR_RUST_REUSE:-0}" == 1 ]] && producer="$(env -u SDKROOT uv run --no-project python -B -m scripts.apple.simulator_rust restore)"; then
    printf 'Using equivalent simulator Rust input built at %s\n' "$producer"
else
    bash scripts/apple/build-rust-apple.sh --simulator
    if [[ "${GITHUB_REF:-}" == refs/heads/main && "${GITHUB_EVENT_NAME:-}" == push && "${SUWOP_SIMULATOR_RUST_REUSE:-0}" == 1 ]]; then
        if artifact="$(env -u SDKROOT uv run --no-project python -B -m scripts.apple.simulator_rust stage)"; then
            printf 'rust-artifact=%s\n' "$artifact" >> "$GITHUB_OUTPUT"
        else
            echo '::warning::Simulator Rust input could not be retained for reuse.'
        fi
    fi
fi
xcodegen generate
COMMON=(
    -clonedSourcePackagesDirPath "$PWD/DerivedData/SourcePackages" -project Suwop.xcodeproj
    -derivedDataPath DerivedData/SimulatorBuild
    -destination "platform=iOS Simulator,id=$UDID"
    -parallel-testing-enabled NO -maximum-concurrent-test-simulator-destinations 1
    CODE_SIGNING_ALLOWED=NO
)
# Lanes replace these scheme environment values in the xctestrun before running.
xcodebuild "${COMMON[@]}" -scheme SuwopVRT \
    -testLanguage ja -testRegion JP \
    SUWOP_VRT_RECORD=0 SUWOP_VRT_BASELINES=unbound SUWOP_VRT_ARTIFACTS=unbound build-for-testing
if [[ "${SUWOP_DEFER_PHOTOKIT:-0}" == 1 ]]; then
    uv run --no-project python -m scripts.apple.simulator_products stage-vrt "$OUTPUT" "$SOURCE_IDENTITY"
else
    xcodebuild "${COMMON[@]}" -scheme SuwopPhotoKit build-for-testing
    uv run --no-project python -m scripts.apple.simulator_products stage "$OUTPUT" "$SOURCE_IDENTITY"
fi
