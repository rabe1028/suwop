# scripts

Helpers for building, testing and verifying Suwop. Start from a `make` target; call a script directly only when the target does not expose the option you need.

Run Python helpers as modules from the checkout root, for example `uv run --no-project python -m scripts.vrt.vrt_lanes durations`. Shell entry points change to the checkout themselves, except `repo/install-hooks.sh`, which installs into the Git repository of the current directory. Run that one from the checkout root.

| Directory | What it owns | Entry points |
|---|---|---|
| `apple/` | Rust Apple slices (build, stamp, equivalent-artifact restore) and simulator test products | `make apple-core`, `make apple-build`, `make simulator-products`; CI release-slice and setup-ci steps |
| `vrt/` | Visual regression runs, CI lane selection and aggregation, XCTest inventory, recorded fixtures, flowreview trace capture | `make vrt`, `make vrt-record`, `make vrt-capture`, `make vrt-ci-host`, `make vrt-ci-ui-%`, `make flowreview-capture PROFILE=<id> OUT=<empty dir> [CONTEXT=<id>] [CHECKOUT=<base checkout>] [FLOWS=<dir>]` |
| `acceptance/` | Native acceptance: PhotoKit, authorization, provider config, host logic, macOS hostless suites, protected Live and Private Video | `make apple-native-test`, `make apple-photo-authorization-test`, `make immich-provider-config-test`, `make host-logic-test`, `make private-live-mac-test`, `make private-video-mac-test`, `make apple-ci-verify`, `make test-swift` |
| `immich/` | Real-server integration: Compose preflight, bootstrap, parallel workers, image pulls, live-graph query | `make integration`; Immich parallel workflow |
| `codegen/` | Swift DTO generation and drift check, Core ML conversion, tokenizer packing | `make generate-types`, `make check-generated`, `make coreml-models` |
| `repo/` | Tool pins, Git hooks, architecture lint, formal transfer model | `make setup`, `make lint`, `make test`, `make check-transfer-model` |
| `perf/` | Gallery performance, trace gates, release preflight, CI resource metrics | `make gallery-performance`; manual commands in `docs/performance.md` and `docs/ci-efficiency.md` |
| `lib/` | Code shared across workflows: `verify` (source-bound receipts, process groups, local and CI validation runs) and `actions_jobs` | `uv run --no-project python -m scripts.lib.verify run --label <name> -- make <target>` |

Tests live next to what they cover, in each directory's `tests/`, and run with `make test-infra`.

Some paths are inputs to CI caches: `apple/build-rust-apple.sh`, `apple/apple_slices.py`, `apple/apple-release-workflow.rb` and the simulator-product helpers named in `apple/simulator_rust.py`. Moving or renaming them invalidates the Rust slice caches once.
