#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."

# make test-swift has already built the host Rust XCFramework used by this bundle.
products="$PWD/DerivedData/ExternalImportMac"
out="$products/Build/Products/Debug"
xcodegen generate
xcodebuild -clonedSourcePackagesDirPath "$PWD/DerivedData/SourcePackages" \
    -project Suwop.xcodeproj -scheme SuwopExternalImportMac -configuration Debug \
    -destination 'platform=macOS,arch=arm64' -derivedDataPath "$products" \
    CODE_SIGNING_ALLOWED=NO -showBuildTimingSummary build-for-testing
xcrun xctest -XCTest All "$out/SuwopExternalImportMacTests.xctest"
