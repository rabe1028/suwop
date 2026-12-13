# Pinned tools come from mise.toml/mise.lock (`make setup`); hooks need no shell activation.
export PATH := $(shell mise bin-paths 2>/dev/null | tr '\n' ':')$(PATH)
export CARGO_BUILD_JOBS ?= 2
APPLE_RUST_BUILD_ARGS ?=
APPLE_PACKAGE_CACHE := $(CURDIR)/DerivedData/SourcePackages
APPLE_IOS_BUILD = xcodebuild -clonedSourcePackagesDirPath "$(APPLE_PACKAGE_CACHE)" -project Suwop.xcodeproj -scheme SuwopiOS -destination 'generic/platform=iOS Simulator' -derivedDataPath DerivedData/iOS CODE_SIGNING_ALLOWED=NO build
export DEVELOPER_DIR ?= /Applications/Xcode.app/Contents/Developer
export MACOSX_DEPLOYMENT_TARGET ?= 27.0
export IPHONEOS_DEPLOYMENT_TARGET ?= 27.0
ifeq ($(shell uname -s),Darwin)
export SDKROOT := $(shell DEVELOPER_DIR="$(DEVELOPER_DIR)" xcrun --sdk macosx --show-sdk-path)
endif

.PHONY: setup lint lint-common lint-swift format test check audit generate-types check-generated apple-core apple-build integration setup-vrt vrt vrt-record vrt-capture coreml-models
MISE_INSTALL = mise install --locked $$(mise ls --local --no-header 2>/dev/null | awk '{print $$1}')

setup:
	$(MISE_INSTALL)
	bash scripts/repo/install-hooks.sh

lint-common:
	bash scripts/repo/check-tools.sh
	env cargo fmt --all -- --check
	env cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
	$(MAKE) flowreview-lint
	env cargo deny --locked --all-features check bans sources
	env ruff check scripts
	env ruff format --check scripts
	env shellcheck $$(git ls-files 'scripts/*.sh') .githooks/*
	env actionlint
	uv run --no-project python -m scripts.repo.check_architecture
	uv run --no-project python -m scripts.repo.check_catalog_structure
	@if [ "$${SUWOP_CLEAN_CHECK:-0}" = "1" ]; then cargo clean; fi
	bash scripts/codegen/check-generated.sh

lint-swift:
	env swiftformat App Sources Tests VRT NativeAcceptance --lint --config .swiftformat
	env TOOLCHAIN_DIR="$${TOOLCHAIN_DIR:-$(DEVELOPER_DIR)/Toolchains/XcodeDefault.xctoolchain}" swiftlint lint --strict --quiet

lint: lint-common
	@if [ "$$(uname -s)" = Darwin ]; then $(MAKE) lint-swift; fi

format:
	env cargo fmt --all
	env ruff check --fix scripts
	env ruff format scripts
	@if [ "$$(uname -s)" = Darwin ]; then env swiftformat App Sources Tests VRT NativeAcceptance --config .swiftformat; fi

test:
	$(MAKE) test-infra
	bash scripts/repo/test-tools.sh
	bash scripts/repo/test-hooks.sh
	$(MAKE) flowreview-test
	$(MAKE) test-rust
	@if [ "$${SUWOP_CLEAN_CHECK:-0}" = "1" ]; then cargo clean; fi
	@if [ "$$(uname -s)" = Darwin ]; then $(MAKE) test-swift; fi

# The real Rust-to-Swift bridge; Apple-only.
.PHONY: test-swift test-swift-package
SWIFT_TEST_RUST_BUILD_ARGS ?= --host

test-swift: test-swift-package
	bash scripts/acceptance/test-external-import-mac.sh

test-swift-package:
	bash scripts/apple/build-rust-apple.sh $(SWIFT_TEST_RUST_BUILD_ARGS)
	@if [ "$${SUWOP_CLEAN_CHECK:-0}" = "1" ]; then cargo clean; fi
	swift test -Xswiftc -warnings-as-errors

check: lint
	@if [ "$${SUWOP_CLEAN_CHECK:-0}" = "1" ]; then cargo clean; fi
	$(MAKE) test
	$(MAKE) check-transfer-model

# tools/flowreview is its own Cargo workspace, so the root fmt, clippy and nextest runs skip it.
.PHONY: flowreview-check flowreview-lint flowreview-test
FLOWREVIEW_MANIFEST := --manifest-path tools/flowreview/Cargo.toml
flowreview-check: flowreview-lint flowreview-test

flowreview-lint:
	env cargo fmt $(FLOWREVIEW_MANIFEST) --check
	env cargo clippy --locked $(FLOWREVIEW_MANIFEST) --all-targets -- -D warnings
	env cargo run --locked --quiet $(FLOWREVIEW_MANIFEST) -- check VRT/Flows
	env cargo run --locked --quiet $(FLOWREVIEW_MANIFEST) -- check-shards VRT/Flows VRT/flow-shards.json
	@if [ "$${SUWOP_CLEAN_CHECK:-0}" = "1" ]; then cargo clean $(FLOWREVIEW_MANIFEST); fi

flowreview-test:
	env cargo test --locked $(FLOWREVIEW_MANIFEST)
	@if [ "$${SUWOP_CLEAN_CHECK:-0}" = "1" ]; then cargo clean $(FLOWREVIEW_MANIFEST); fi

.PHONY: flowreview-capture
CHECKOUT ?= $(CURDIR)
FLOWS ?= VRT/Flows
flowreview-capture:
ifneq ($(strip $(PROFILE)),)
	bash scripts/vrt/flowreview-capture.sh "$(CHECKOUT)" "$(FLOWS)" "$(CONTEXT)" "$(PROFILE)" "$(OUT)"
else
	@test -n "$(OUT)" || { echo 'flowreview-capture requires OUT' >&2; exit 2; }
	@profiles="$$(cargo run --locked --quiet $(FLOWREVIEW_MANIFEST) -- profiles "$(FLOWS)")" || exit $$?; \
	for profile in $$profiles; do \
		bash scripts/vrt/flowreview-capture.sh "$(CHECKOUT)" "$(FLOWS)" "$(CONTEXT)" "$$profile" "$(OUT)/$$profile" || exit $$?; \
	done
endif

audit:
	env cargo deny --locked --all-features check advisories

.PHONY: check-transfer-model
check-transfer-model:
	uv run --no-project python -B -m scripts.repo.check_transfer_model

generate-types:
	@set -e; \
		temp="$$(mktemp -d)"; \
		trap 'rm -rf "$$temp"' EXIT; \
		cargo run --locked --quiet -p suwop-core --features swift-schema --bin schema > "$$temp/schema.json"; \
		uv run --no-project python -m scripts.codegen.generate_swift Sources/SuwopShell/Generated/Types.swift < "$$temp/schema.json"

check-generated:
	bash scripts/codegen/check-generated.sh

# Release apps must bundle these; other builds run with content search unavailable.
coreml-models:
	bash scripts/codegen/coreml-models.sh

apple-core:
	bash scripts/apple/build-rust-apple.sh $(APPLE_RUST_BUILD_ARGS)
	@if [ "$${SUWOP_CLEAN_CHECK:-0}" = "1" ]; then \
		cargo clean && rm -rf Generated/RustSlices; \
	fi

apple-build: apple-core
	xcodegen generate
	$(APPLE_IOS_BUILD)
	xcodebuild -clonedSourcePackagesDirPath "$(APPLE_PACKAGE_CACHE)" -project Suwop.xcodeproj -scheme SuwopmacOS -destination 'generic/platform=macOS' -derivedDataPath "$${SUWOP_MACOS_DERIVED_DATA:-DerivedData/macOS}" CODE_SIGNING_ALLOWED=NO build

.PHONY: apple-ci-verify
# Build both apps from the slices already packaged for the Swift bridge suite.
apple-ci-verify:
	$(MAKE) test-swift-package SWIFT_TEST_RUST_BUILD_ARGS="$(APPLE_RUST_BUILD_ARGS)"
	xcodegen generate
	$(APPLE_IOS_BUILD)
	bash scripts/acceptance/test-mac-verification.sh

integration:
	bash scripts/immich/immich-integration-test.sh

# simslim is a macOS entry in mise.toml.
setup-vrt:
	$(MISE_INSTALL)

vrt-capture:
	bash scripts/vrt/vrt.sh --capture

vrt:
	bash scripts/vrt/vrt.sh

vrt-record:
	bash scripts/vrt/vrt.sh --record

.PHONY: gallery-performance
gallery-performance:
	bash scripts/perf/gallery-performance.sh

.PHONY: immich-provider-config-test
immich-provider-config-test:
	bash scripts/acceptance/immich-provider-config-test.sh

.PHONY: apple-native-test
apple-native-test:
	bash scripts/acceptance/apple-native-test.sh

.PHONY: apple-photo-authorization-test
PHOTO_AUTHORIZATION_CASE ?= full
apple-photo-authorization-test:
	bash scripts/acceptance/apple-photo-authorization-test.sh "$(PHOTO_AUTHORIZATION_CASE)"

.PHONY: sharing-test
sharing-test:
	xcodegen generate
	xcodebuild -clonedSourcePackagesDirPath "$(APPLE_PACKAGE_CACHE)" -project Suwop.xcodeproj -scheme SuwopSharing -destination 'platform=macOS' -derivedDataPath "$${SUWOP_MACOS_DERIVED_DATA:-DerivedData/Sharing}" CODE_SIGNING_ALLOWED=NO test

# nextest runs every test binary in parallel processes; it does not run doctests.
# RUST_TEST_ARGS=--release runs the same suite against optimized builds.
RUST_TEST_ARGS ?=
.PHONY: test-rust
test-rust:
	env cargo nextest run --locked --workspace --all-features $(RUST_TEST_ARGS)
	env cargo test --locked --workspace --all-features --doc $(RUST_TEST_ARGS)

# Simulator test products shared by CI's simulator lanes (SUWOP_SIMULATOR_PRODUCTS).
.PHONY: simulator-products
simulator-products:
	bash scripts/apple/simulator-products.sh DerivedData/SimulatorProducts/current

.PHONY: test-infra
test-infra:
	uv run --no-project python -B -m unittest discover -s scripts -t . -p 'test_*.py' -v

.PHONY: private-video-mac-test
private-video-mac-test:
	bash scripts/acceptance/private-video-mac-test.sh

.PHONY: private-live-mac-test
private-live-mac-test:
	bash scripts/acceptance/private-live-mac-test.sh

.PHONY: vrt-ci-host
vrt-ci-host:
	bash scripts/vrt/vrt.sh --ci-lane host-snapshots

# One of the duration-balanced UI shards, e.g. make vrt-ci-ui-2.
vrt-ci-ui-%:
	bash scripts/vrt/vrt.sh --ci-lane ui-$*

# Simulator-free subset of the VRT host tests; existing iOS gates stay intact.
.PHONY: host-logic-test
host-logic-test:
	bash scripts/acceptance/host-logic-test.sh
