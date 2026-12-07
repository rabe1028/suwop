#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."

derived="${SUWOP_MACOS_DERIVED_DATA:-DerivedData/macOS}"
results="$derived/VerificationResults"
mkdir -p "$results"
results="$(mktemp -d "$results/run.XXXXXX")"
printf 'Mac verification logs: %s\n' "$results"

xcodebuild -clonedSourcePackagesDirPath "$PWD/DerivedData/SourcePackages" \
    -project Suwop.xcodeproj -scheme SuwopMacVerify -configuration Debug \
    -destination 'platform=macOS' -derivedDataPath "$derived" \
    CODE_SIGNING_ALLOWED=NO build-for-testing

products="$(cd "$derived/Build/Products/Debug" && pwd)"
export DYLD_FRAMEWORK_PATH="$products:$products/PackageFrameworks"
# All three are hostless unit-test bundles. The signed UI suite uses its separate Xcode entry point.
for bundle in SuwopExternalImportMacTests SuwopSharingTests SuwopPrivateVideoMacTests; do
    log="$results/$bundle.log"
    xcrun xctest -XCTest All "$products/$bundle.xctest" 2>&1 | tee "$log"
    # A successful invocation with an empty suite must not satisfy the gate.
    if ! grep -Eq '^[[:space:]]*Executed [1-9][0-9]* tests?, with 0 failures' "$log"; then
        printf 'No passing tests recorded for %s\n' "$bundle" >&2
        exit 1
    fi
done
