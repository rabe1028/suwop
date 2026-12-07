#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
if command -v mise > /dev/null; then PATH="$(mise bin-paths | tr '\n' ':')$PATH"; fi
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
export CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}"
export CARGO_PROFILE_DEV_DEBUG="${CARGO_PROFILE_DEV_DEBUG:-0}"
if [[ "$(uname -s)" != Darwin || "$(uname -m)" != arm64 ]]; then
    echo 'Native acceptance requires Apple Silicon and the pinned Xcode / iOS runtime.' >&2
    exit 1
fi
config() { uv run --no-project python -m scripts.vrt.vrt config "$1"; }
EXPECTED_XCODE="$(printf 'Xcode %s\nBuild version %s' "$(config xcode)" "$(config xcode_build)")"
if [[ "$(xcodebuild -version)" != "$EXPECTED_XCODE" || "$(simslim --version)" != "simslim $(config simslim)" ]]; then
    echo 'Select the pinned environment in VRT/environment.json; run make setup-vrt.' >&2
    exit 1
fi
mkdir -p DerivedData
# Keep the VRT lock, but give Photos its own simulator and launchd profile.
mkdir DerivedData/VRT.lock || { echo 'Another simulator test owns the checkout lock.' >&2; exit 1; }
trap 'rmdir DerivedData/VRT.lock' EXIT
SIMULATORS="$(xcrun simctl list --json)"
SECOND_DEVICE_NAME="$(uv run --no-project python -m scripts.vrt.vrt worker-name)"
STALE_WORKER="$(uv run --no-project python -m scripts.vrt.vrt device "$SECOND_DEVICE_NAME" <<< "$SIMULATORS")"
if [[ -n "$STALE_WORKER" ]]; then
    echo 'The host VRT worker still exists. Re-run the two-worker host lane to reclaim it before PhotoKit.' >&2
    exit 1
fi
VRT_DEVICE="$(uv run --no-project python -m scripts.vrt.vrt device <<< "$SIMULATORS")"
if [[ -n "$VRT_DEVICE" ]]; then
    uv run --no-project python -m scripts.vrt.vrt require-stopped-device "$VRT_DEVICE" <<< "$SIMULATORS"
fi
PHOTO_DEVICE_NAME="$(uv run --no-project python -m scripts.vrt.vrt name) PhotoKit"
UDID="$(uv run --no-project python -m scripts.vrt.vrt device "$PHOTO_DEVICE_NAME" <<< "$SIMULATORS")"
if [[ -z "$UDID" ]]; then
    UDID="$(xcrun simctl create "$PHOTO_DEVICE_NAME" "$(config device)" "$(config runtime)")"
fi
ARTIFACTS="$PWD/DerivedData/PhotoKitArtifacts/$(date -u +%Y%m%dT%H%M%SZ)-$$"
mkdir -p "$ARTIFACTS"
touch "$ARTIFACTS/stages.tsv"
boot_requested=0
cleanup() {
    local status=$?
    if [[ "$boot_requested" == 1 ]] && ! xcrun simctl shutdown "$UDID" > "$ARTIFACTS/shutdown.log" 2>&1; then
        status=1
    fi
    uv run --no-project python -m scripts.acceptance.native_acceptance report "$ARTIFACTS" "$status" "$UDID"
    rmdir DerivedData/VRT.lock
    echo "PhotoKit artifacts: $ARTIFACTS"
    exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
stage() {
    local label=$1 started=$SECONDS status=0
    shift
    echo "PhotoKit: $label"
    "$@" > "$ARTIFACTS/$label.log" 2>&1 || status=$?
    printf '%s\t%s\t%s\n' "$label" "$((SECONDS - started))" "$status" >> "$ARTIFACTS/stages.tsv"
    if [[ "$status" != 0 ]]; then tail -80 "$ARTIFACTS/$label.log"; return "$status"; fi
}
if [[ -n "${SUWOP_SIMULATOR_PRODUCTS:-}" && ! -f "$SUWOP_SIMULATOR_PRODUCTS/photokit-rust.json" ]]; then
    # The combined bundle also serves local callers that prebuild both schemes.
    photokit_products() {
        uv run --no-project python -m scripts.apple.simulator_products prepare-photokit \
            "$SUWOP_SIMULATOR_PRODUCTS" > "$ARTIFACTS/products.txt"
    }
    stage products photokit_products
    { read -r XCTESTRUN; read -r HOST_APP; } < "$ARTIFACTS/products.txt"
    ARGS=(
        -xctestrun "$XCTESTRUN" -destination "platform=iOS Simulator,id=$UDID"
        -parallel-testing-enabled NO -maximum-concurrent-test-simulator-destinations 1
    )
else
    if [[ -n "${SUWOP_SIMULATOR_PRODUCTS:-}" ]]; then
        stage rust-inputs uv run --no-project python -m scripts.apple.simulator_products prepare-photokit-rust \
            "$SUWOP_SIMULATOR_PRODUCTS"
    else
        stage rust-simulator bash scripts/apple/build-rust-apple.sh --simulator
    fi
    stage project xcodegen generate
    ARGS=(
        -clonedSourcePackagesDirPath "$PWD/DerivedData/SourcePackages"
        -project Suwop.xcodeproj -scheme SuwopPhotoKit
        -destination "platform=iOS Simulator,id=$UDID" -derivedDataPath DerivedData/PhotoKit
        -parallel-testing-enabled NO -maximum-concurrent-test-simulator-destinations 1
        CODE_SIGNING_ALLOWED=NO
    )
    stage build xcodebuild "${ARGS[@]}" build-for-testing
    HOST_APP=DerivedData/PhotoKit/Build/Products/Debug-iphonesimulator/SuwopPhotoKitHost.app
fi
boot_requested=1
stage slim simslim on "$UDID" --profile NativeAcceptance/simslim.json
stage profile simslim verify "$UDID" --profile NativeAcceptance/simslim.json --json
stage photos-services simslim doctor "$UDID" --requires photos --json
stage memory simslim measure "$UDID" --json
stage install xcrun simctl install "$UDID" "$HOST_APP"
stage permission xcrun simctl privacy "$UDID" grant photos jp.rabe1028.suwop.photokit.acceptance
stage native xcodebuild "${ARGS[@]}" -resultBundlePath "$ARTIFACTS/Tests.xcresult" test-without-building
stage coverage uv run --no-project python -m scripts.acceptance.native_acceptance coverage "$ARTIFACTS"
