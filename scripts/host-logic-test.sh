#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
export TZ=UTC
derived="$PWD/DerivedData/HostLogic"
mkdir -p "$derived/Results"
result="$(mktemp -d "$derived/Results/run.XXXXXX")"
printf 'Mac host logic logs: %s\n' "$result"
bash scripts/build-rust-apple.sh --host > "$result/rust.log" 2>&1 || {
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
    tail -60 "$result/build.log" >&2
    exit 1
}
products="$derived/Build/Products/Debug"
DYLD_FRAMEWORK_PATH="$products:$products/PackageFrameworks" \
    xcrun xctest "$products/SuwopHostLogicTests.xctest" > "$result/tests.log" 2>&1 || {
    tail -45 "$result/tests.log" >&2
    exit 1
}
# Native XCTest may exit successfully on an empty suite; require unique actual completions.
summary="$(grep -E 'Executed [1-9][0-9]* tests?, with 0 failures' "$result/tests.log" | tail -1)"
cases="$(grep -Ec "^Test Case '.+' passed " "$result/tests.log")"
unique="$(grep -E "^Test Case '.+' passed " "$result/tests.log" | cut -d "'" -f 2 | sort -u | wc -l | tr -d ' ')"
[[ "$cases" == "$unique" && "$summary" == *"Executed $cases test"* && "$cases" -gt 0 ]] || {
    echo 'Native host logic did not record a complete, unique passing suite.' >&2
    exit 1
}
printf 'Native host logic: %s\n' "$summary"
