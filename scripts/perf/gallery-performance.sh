#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
if command -v mise > /dev/null; then PATH="$(mise bin-paths | tr '\n' ':')$PATH"; fi
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
export CARGO_TARGET_DIR="$PWD/target"

DEVICE=""
CATALOG=""
RUNS=1
SELF_DRIVEN=0
WINDOWED=0
MAC=0
SCHEME=SuwopGalleryPerformance
HOST=SuwopGalleryPerformanceHost
SIZES=(10000 100000)
usage() {
    echo 'Usage: gallery-performance.sh [--windowed|--mac-window|--core] [--device UDID] [--catalog PATH] [--runs N] [10000|100000]' >&2
    exit 2
}
while (( $# )); do
    case "$1" in
        --core) SCHEME=SuwopCorePerformanceHost; HOST=$SCHEME ;;
        --mac-window) MAC=1; WINDOWED=1 ;;
        --windowed) WINDOWED=1; SELF_DRIVEN=1 ;;
        --device) DEVICE=${2:?Missing device}; SELF_DRIVEN=1; shift ;;
        --catalog) CATALOG=${2:?Missing catalog}; SELF_DRIVEN=1; shift ;;
        --runs) RUNS=${2:?Missing run count}; SELF_DRIVEN=1; shift ;;
        10000|100000) SIZES=("$1") ;;
        *) usage ;;
    esac
    shift
done
if [[ "$SCHEME" == SuwopCorePerformanceHost ]]; then
    [[ -n "$DEVICE" && "$WINDOWED" == 0 && -z "$CATALOG" && "${#SIZES[@]}" == 2 && "$RUNS" == 1 ]] || usage
fi
[[ "$MAC" == 0 || -z "$DEVICE" ]] || usage
[[ "$WINDOWED" == 0 || -z "$CATALOG" ]] || usage
[[ "$RUNS" =~ ^[1-9][0-9]*$ ]] || usage
[[ -z "$CATALOG" || ( -f "$CATALOG" && ${#SIZES[@]} == 1 ) ]] || usage
if [[ -n "$DEVICE" ]]; then
    : "${SUWOP_SIGN_IDENTITY:?Set signing identity}" "${SUWOP_SIGN_PROFILE:?Set provisioning profile path}"
    [[ -f "$SUWOP_SIGN_PROFILE" ]] || usage
fi
if [[ "$(uname -s)" != Darwin || "$(uname -m)" != arm64 ]]; then
    echo 'Gallery performance requires an Apple Silicon Mac.' >&2
    exit 1
fi

mkdir -p DerivedData/GalleryPerformance
mkdir DerivedData/VRT.lock || { echo 'Another simulator build owns the checkout lock.' >&2; exit 1; }
ARTIFACTS=""
UDID=""
CORE=Generated/RustCore.xcframework
PRIOR_CORE=""
CORE_BUILD_STARTED=0
simulator_state() {
    xcrun simctl list devices --json "$UDID" |
        uv run --no-project python -m scripts.perf.gallery_performance simulator-state "$UDID"
}
cleanup() {
    local status=$?
    if [[ -n "$UDID" && "$(simulator_state)" != Shutdown ]]; then
        # Keep the run-owned simulator for diagnosis.
        if ! xcrun simctl shutdown "$UDID" > "$ARTIFACTS/shutdown.log" 2>&1 &&
            [[ "$(simulator_state)" != Shutdown ]]; then
            status=1
        fi
    fi
    if [[ "$CORE_BUILD_STARTED" == 1 && ( -e "$CORE" || -L "$CORE" ) ]]; then
        mv "$CORE" "$ARTIFACTS/RustCore.xcframework" || status=1
    fi
    if [[ -n "$PRIOR_CORE" && ( -e "$PRIOR_CORE" || -L "$PRIOR_CORE" ) ]]; then
        if [[ -e "$CORE" || -L "$CORE" ]]; then
            echo "Could not restore $CORE. The prior contents are preserved at $PRIOR_CORE." >&2
            status=1
        else
            mv "$PRIOR_CORE" "$CORE" || status=1
        fi
    fi
    rmdir DerivedData/VRT.lock || status=1
    exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
ARTIFACTS="$(mktemp -d "$PWD/DerivedData/GalleryPerformance/run.XXXXXXXX")"
echo "Gallery performance artifacts: $ARTIFACTS"
config() { uv run --no-project python -m scripts.vrt.vrt config "$1"; }
stage() {
    local label=$1 status=0
    shift
    echo "Gallery performance: $label"
    "$@" > "$ARTIFACTS/$label.log" 2>&1 || status=$?
    if [[ "$status" != 0 ]]; then tail -80 "$ARTIFACTS/$label.log"; fi
    return "$status"
}

collect_app_evidence() {
    local count=$1 directory=$2 container file status=0
    if [[ "$(simulator_state)" != Booted ]]; then
        echo 'Restoring the run-owned Simulator for app evidence collection.'
        xcrun simctl bootstatus "$UDID" -b || return 1
    fi
    container="$(xcrun simctl get_app_container "$UDID" jp.rabe1028.suwop.gallery-performance data)" || return 1
    for file in app.json trace.json; do
        if [[ -f "$container/Documents/GalleryPerformance-$count/$file" ]]; then
            cp "$container/Documents/GalleryPerformance-$count/$file" "$directory/$file" || status=1
        else
            echo "Missing generated app evidence: $file" >&2
            status=1
        fi
    done
    return "$status"
}

xcodebuild -version > "$ARTIFACTS/xcode.txt"
perf() { uv run --no-project python -m scripts.perf.gallery_performance "$@"; }
TARGET=aarch64-apple-ios-sim
SDK=iphonesimulator
if [[ "$MAC" == 1 ]]; then
    TARGET=aarch64-apple-darwin
    SDK=macosx
elif [[ -n "$DEVICE" ]]; then
    TARGET=aarch64-apple-ios
    SDK=iphoneos
    perf begin-device "$ARTIFACTS"
else
    EXPECTED_XCODE="$(printf 'Xcode %s\nBuild version %s' "$(config xcode)" "$(config xcode_build)")"
    if [[ "$(cat "$ARTIFACTS/xcode.txt")" != "$EXPECTED_XCODE" ]]; then
        echo 'Select the Xcode pinned in VRT/environment.json with DEVELOPER_DIR.' >&2
        exit 1
    fi
    xcrun simctl list runtimes --json > "$ARTIFACTS/runtimes.json"
    uv run --no-project python -m scripts.perf.gallery_performance begin "$ARTIFACTS"
fi
if [[ -e "$CORE" || -L "$CORE" ]]; then
    PRIOR_CORE="$ARTIFACTS/prior-rust-core.xcframework"
    mv "$CORE" "$PRIOR_CORE"
fi
CORE_BUILD_STARTED=1
mkdir -p Generated/RustHeaders/CSuwop
cp Sources/CSuwop/include/{module.modulemap,suwop.h} Generated/RustHeaders/CSuwop/
SDKROOT="$(xcrun --sdk "$SDK" --show-sdk-path)"
FEATURES=perf
# Only the self-driven synthetic benchmark can attest that its generated data is unchanged.
if [[ "$SELF_DRIVEN" == 1 && "$WINDOWED" == 0 && "$SCHEME" == SuwopGalleryPerformance ]]; then
    FEATURES=perf,apple-history
fi
printf '%s\n' "$FEATURES" > "$ARTIFACTS/features.txt"
stage rust env SDKROOT="$SDKROOT" IPHONEOS_DEPLOYMENT_TARGET=27.0 cargo build -p suwop-ffi \
    --features "$FEATURES" --target "$TARGET" --locked --release --offline
stage package xcodebuild -create-xcframework -library "target/$TARGET/release/libsuwop_ffi.a" \
    -headers Generated/RustHeaders -output "$CORE"
stage project xcodegen generate
if [[ "$MAC" == 1 ]]; then
    stage build xcodebuild -project Suwop.xcodeproj -scheme SuwopWindowMac -configuration Release \
        -destination 'generic/platform=macOS' -derivedDataPath "$ARTIFACTS/build" CODE_SIGNING_ALLOWED=NO build
    open "$ARTIFACTS/build/Build/Products/Release/SuwopWindowMac.app"
    exit 0
fi
DESTINATION=generic/platform=iOS
if [[ -z "$DEVICE" ]]; then
    UDID="$(xcrun simctl create "Suwop Gallery Performance $(basename "$ARTIFACTS")" "$(config device)" "$(config runtime)")"
    printf '%s\n' "$UDID" > "$ARTIFACTS/simulator.txt"
    DESTINATION="platform=iOS Simulator,id=$UDID"
fi
ARGS=(
    -project Suwop.xcodeproj -scheme "$SCHEME" -configuration Release
    -destination "$DESTINATION" -derivedDataPath "$ARTIFACTS/build"
    -clonedSourcePackagesDirPath "$ARTIFACTS/build/SourcePackages" -disableAutomaticPackageResolution
    CODE_SIGNING_ALLOWED=NO
)
TEST_ARGS=(
    -parallel-testing-enabled NO -maximum-concurrent-test-simulator-destinations 1
    -testLanguage ja -testRegion JP
)
xcodebuild "${ARGS[@]}" -showBuildSettings -json > "$ARTIFACTS/build-settings.json"
if [[ "$SELF_DRIVEN" == 1 ]]; then
    stage build xcodebuild "${ARGS[@]}" build
    BUNDLE=jp.rabe1028.suwop.gallery-performance
    APP="$ARTIFACTS/build/Build/Products/Release-$SDK/$HOST.app"
    if [[ -n "$DEVICE" ]]; then
        cp "$SUWOP_SIGN_PROFILE" "$APP/embedded.mobileprovision"
        security cms -D -i "$SUWOP_SIGN_PROFILE" | perf entitlements "$ARTIFACTS/signing.plist" "$BUNDLE"
        for item in "$APP"/Frameworks/*; do
            if [[ -e "$item" ]]; then codesign --force --sign "$SUWOP_SIGN_IDENTITY" --timestamp=none "$item"; fi
        done
        codesign --force --sign "$SUWOP_SIGN_IDENTITY" --timestamp=none --entitlements "$ARTIFACTS/signing.plist" "$APP"
        codesign --verify --deep --strict "$APP"
        stage install xcrun devicectl device install app --device "$DEVICE" "$APP"
        if [[ "$SCHEME" == SuwopCorePerformanceHost ]]; then
            uv run --no-project python scripts/perf/catalog_bench.py --core --device "$DEVICE" | tee "$ARTIFACTS/core.jsonl"
            exit 0
        fi
        DOMAIN=(--device "$DEVICE" --domain-type appDataContainer --domain-identifier "$BUNDLE")
    else
        stage boot xcrun simctl bootstatus "$UDID" -b
        stage install xcrun simctl install "$UDID" "$APP"
        CONTAINER="$(xcrun simctl get_app_container "$UDID" "$BUNDLE" data)"
    fi

    copy_report() {
        local file=$1
        if [[ -n "$DEVICE" ]]; then
            xcrun devicectl device copy from "${DOMAIN[@]}" --source "$REMOTE/$file" --destination "$CASE/$file"
        else
            cp "$CONTAINER/$REMOTE/$file" "$CASE/$file"
        fi
    }

    for count in "${SIZES[@]}"; do
        for ((iteration=1; iteration<=RUNS; iteration++)); do
            RUN="$(uuidgen)"
            PREFIX="$count/$iteration"
            mkdir -p "$ARTIFACTS/$PREFIX"
            echo "$RUN" > "$ARTIFACTS/$PREFIX/run.txt"
            IMPORT=0
            SCENARIOS=(scan S1 S2 S4)
            if [[ "$WINDOWED" == 1 ]]; then SCENARIOS=(windowS2); fi
            if [[ -n "$CATALOG" ]]; then
                IMPORT=1
                SCENARIOS=(S1 S2 S4)
                if [[ -n "$DEVICE" ]]; then
                    stage "$PREFIX/upload" xcrun devicectl device copy to "${DOMAIN[@]}" \
                        --source "$CATALOG" --destination "Documents/$RUN.sqlite3"
                else
                    cp "$CATALOG" "$CONTAINER/Documents/$RUN.sqlite3"
                fi
            fi
            for scenario in "${SCENARIOS[@]}"; do
                CASE="$ARTIFACTS/$PREFIX/$scenario"
                REMOTE="Documents/$RUN/$scenario"
                mkdir "$CASE"
                if [[ -n "$DEVICE" ]]; then
                    stage "$PREFIX/$scenario/launch" env DEVICECTL_CHILD_SUWOP_BENCH_PHOTOS="$count" \
                        DEVICECTL_CHILD_SUWOP_BENCH_SCENARIO="$scenario" DEVICECTL_CHILD_SUWOP_BENCH_RUN="$RUN" \
                        DEVICECTL_CHILD_SUWOP_BENCH_IMPORT="$IMPORT" xcrun devicectl device process launch \
                        --device "$DEVICE" --terminate-existing "$BUNDLE"
                else
                    stage "$PREFIX/$scenario/launch" env SIMCTL_CHILD_SUWOP_BENCH_PHOTOS="$count" \
                        SIMCTL_CHILD_SUWOP_BENCH_SCENARIO="$scenario" SIMCTL_CHILD_SUWOP_BENCH_RUN="$RUN" \
                        SIMCTL_CHILD_SUWOP_BENCH_IMPORT="$IMPORT" xcrun simctl launch --terminate-running-process "$UDID" "$BUNDLE"
                fi
                IMPORT=0
                deadline=$((SECONDS + 1800))
                until copy_report app.json > "$CASE/poll.log" 2>&1 && [[ -s "$CASE/app.json" ]]; do
                    if (( SECONDS >= deadline )); then echo "Timed out waiting for $scenario" >&2; exit 1; fi
                    sleep 2
                done
                copy_report trace.json > "$CASE/copy.log" 2>&1
                perf measure "$CASE" "$count" "$RUN"
            done
        done
    done
    perf aggregate "$ARTIFACTS" "$RUNS" "$CATALOG" "${SIZES[@]}"
    exit 0
fi
stage build xcodebuild "${ARGS[@]}" build-for-testing
stage boot xcrun simctl bootstatus "$UDID" -b
RUN_STATUS=0
for count in "${SIZES[@]}"; do
    case "$count" in
        10000) method=testTenThousandGeneratedPhotos ;;
        100000) method=testHundredThousandGeneratedPhotos ;;
    esac
    CASE="$ARTIFACTS/$count"
    mkdir "$CASE"
    STATUS=0
    stage "$count/ui" xcodebuild "${ARGS[@]}" "${TEST_ARGS[@]}" \
        "-only-testing:SuwopGalleryPerformanceUI/GalleryPerformanceUITests/$method" \
        -resultBundlePath "$CASE/Test.xcresult" test-without-building || STATUS=$?
    if [[ -d "$CASE/Test.xcresult" ]]; then
        stage "$count/summary" xcrun xcresulttool get test-results summary --path "$CASE/Test.xcresult" || STATUS=$?
        stage "$count/tests" xcrun xcresulttool get test-results tests --path "$CASE/Test.xcresult" || STATUS=$?
        stage "$count/export" xcrun xcresulttool export attachments \
            --path "$CASE/Test.xcresult" --output-path "$CASE/attachments" || STATUS=$?
    fi
    stage "$count/container" collect_app_evidence "$count" "$CASE" || STATUS=$?
    if [[ "$STATUS" == 0 ]]; then
        uv run --no-project python -m scripts.perf.performance_report "$CASE/trace.json" > "$CASE/trace-summary.json" ||
            STATUS=$?
    fi
    if [[ "$STATUS" == 0 ]]; then
        uv run --no-project python -m scripts.perf.gallery_performance check "$CASE" || STATUS=$?
    fi
    if [[ "$STATUS" != 0 ]]; then RUN_STATUS="$STATUS"; fi
done
if [[ "$RUN_STATUS" != 0 ]]; then exit "$RUN_STATUS"; fi
uv run --no-project python -m scripts.perf.gallery_performance finish "$ARTIFACTS" "${SIZES[@]}"
