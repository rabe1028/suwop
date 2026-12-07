#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
export TZ=UTC
derived="$PWD/DerivedData/HostLogic"
mkdir -p "$derived/Results"
result="$(mktemp -d "$derived/Results/run.XXXXXX")"
printf 'Mac host logic logs: %s\n' "$result"
bash scripts/apple/build-rust-apple.sh --host > "$result/rust.log" 2>&1 || {
    tail -40 "$result/rust.log" >&2
    exit 1
}
# Xcode selects the macOS deployment target from the project; make exports both SDK targets.
unset IPHONEOS_DEPLOYMENT_TARGET
xcodegen generate > "$result/project.log" 2>&1 || {
    cat "$result/project.log" >&2
    exit 1
}
xcodebuild -clonedSourcePackagesDirPath "$PWD/DerivedData/SourcePackages" \
    -project Suwop.xcodeproj -scheme SuwopHostLogic -destination 'platform=macOS' \
    -derivedDataPath "$derived" -configuration Debug \
    CODE_SIGNING_ALLOWED=NO build-for-testing > "$result/build.log" 2>&1 || {
    grep -E ': error: ' "$result/build.log" | sort -u | head -40 >&2 || true
    tail -60 "$result/build.log" >&2
    exit 1
}
exec bash scripts/acceptance/run-host-logic-tests.sh "$derived/Build/Products/Debug" "$result"
