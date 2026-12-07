#!/usr/bin/env bash
# Instrument a disposable, clean checkout; use the same driver for both revisions.
set -euo pipefail
driver="$(cd "$(dirname "$0")" && pwd)"
subject="$(cd "$1" && pwd)"
mkdir -p "$2"
out="$(cd "$2" && pwd)"
cd "$subject"
tested="$(git rev-parse HEAD)"
[[ "$tested" == "${EXPECTED_SHA:?}" && -z "$(git status --porcelain)" ]] || exit 2
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2
work="$(mktemp -d "${TMPDIR:-/tmp}/video-flow.XXXXXXXX")"
suite=VRT/UITests/ImmichVisibilityUITests.swift
generated=VRT/UITests/VideoFlowPlan.swift
[[ ! -e "$generated" ]]
cp "$suite" "$work/original.swift"
device=""
cleanup() {
    cp "$work/original.swift" "$suite"
    rm -f "$generated"
    if [[ -n "$device" ]]; then xcrun simctl delete "$device"; fi
}
trap cleanup EXIT
uv run --no-project python "$driver/compile.py" --generate "$generated" > "$work/flow-plan.log"
cat "$driver/VideoFlow.swift" >> "$suite"
runtime=com.apple.CoreSimulator.SimRuntime.iOS-26-4
model=com.apple.CoreSimulator.SimDeviceType.iPhone-17-Pro
device="$(xcrun simctl create "Suwop video flow $(uuidgen)" "$model" "$runtime")"
xcrun simctl boot "$device"
xcrun simctl bootstatus "$device" -b > "$work/boot.log"
xcrun simctl status_bar "$device" override --time '9:41'
build_rust=scripts/apple/build-rust-apple.sh
[[ -f "$build_rust" ]] || build_rust=scripts/build-rust-apple.sh
bash "$build_rust" --simulator
xcodegen generate
xcodebuild -project Suwop.xcodeproj -scheme SuwopVRT \
    -clonedSourcePackagesDirPath "$PWD/DerivedData/SourcePackages" \
    -derivedDataPath "$PWD/DerivedData/VideoFlow" -destination "platform=iOS Simulator,id=$device" \
    -parallel-testing-enabled NO -testLanguage ja -testRegion JP CODE_SIGNING_ALLOWED=NO \
    -only-testing:SuwopVRTUI/ImmichVisibilityUITests/testFlow -resultBundlePath "$work/Tests.xcresult" test
TESTED_SHA="$tested" XCODE_VERSION="$(xcodebuild -version)" \
    RUNTIME_JSON="$(xcrun simctl list runtimes --json)" \
    uv run --no-project python "$driver/provenance.py" > "$work/provenance.json"
uv run --no-project python "$driver/report.py" --bundle "$work/Tests.xcresult" --out "$out" --provenance "$work/provenance.json"
