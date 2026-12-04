#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

mkdir -p DerivedData/MacVerification
out=$(mktemp -d "$PWD/DerivedData/MacVerification/result.XXXXXX")
printf 'macOS probe evidence %s\n' "$out"
git rev-parse HEAD > "$out/head.txt"
xcodebuild -version > "$out/xcode.txt"
sw_vers > "$out/macos.txt"

stage() {
    local label=$1 status=0 started=$SECONDS
    shift
    "$@" > "$out/$label.log" 2>&1 || status=$?
    printf '%s\t%s\t%s\n' "$label" "$((SECONDS - started))" "$status" | tee -a "$out/stages.tsv"
    if ((status)); then tail -30 "$out/$label.log"; fi
    return "$status"
}

args=(
    -clonedSourcePackagesDirPath "$PWD/DerivedData/SourcePackages"
    -project Suwop.xcodeproj -scheme SuwopMacVerification -configuration Debug
    -destination 'platform=macOS,arch=arm64' -derivedDataPath "$PWD/DerivedData/MacVerification"
    CODE_SIGNING_ALLOWED=NO
)
stage rust bash scripts/build-rust-apple.sh --host
stage project xcodegen generate
stage build xcodebuild "${args[@]}" build-for-testing
stage test env SUWOP_MAC_PROBE_OUTPUT="$out" xcrun xctest -XCTest All \
    "$PWD/DerivedData/MacVerification/Build/Products/Debug/SuwopMacVerification.xctest"
