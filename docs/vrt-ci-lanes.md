# VRT CI lanes

Local `make vrt` remains the complete host and UI run. Recording is local and
requires explicit reviewed approval; CI never records baselines.

CI runs `make vrt-ci-host` (all host tests and 54 comparisons) and
`make vrt-ci-ui-1` … `make vrt-ci-ui-3` (UI test shards). Lanes never build.
The **iOS test build** job runs `make simulator-products` once: the Rust
simulator library plus `build-for-testing` for the VRT and PhotoKit schemes.
It keeps only runtime bundles and xctestrun files, without static archives,
objects or modules. Its manifest binds the products to the HEAD, source fingerprint and
pinned environment. Each lane's `products` stage rejects products from any
other source and points the xctestrun's scheme environment at this lane's
baselines and artifacts, with recording off. Lanes then run
`test-without-building -xctestrun`, so they need neither Rust, SwiftPM
packages nor XcodeGen. Run locally without `SUWOP_SIMULATOR_PRODUCTS`, a lane
builds its own products first.

The host lane enumerates the entire unfiltered scheme with Xcode and saves
`registered-raw.json`. UI lanes read XCTest method symbols from the same built
test bundles. Each lane saves its normalized `registered-tests.json` before
`select` chooses the whole host bundle or one UI shard. Shards are assigned
longest-first from the measured seconds in
`VRT/ui-test-durations.json`; a test missing from that file counts as the
median, so new tests are always selected exactly once. Each lane must execute
exactly its selected IDs once, pass with zero skips, and retain the pinned
device/configuration. A lane report always says `full_suite_passed: false`.

UI tests dominate VRT time (61 tests took 2,732s serially in run
39049104153), so three shards run on separate macOS runners. The host lane runner
then runs `make apple-native-test` with the same products. PhotoKit service
changes therefore always follow that runner's screenshot comparisons. When tests are added
or change cost, refresh the durations from every UI shard's `compare.log`:
`uv run --no-project python scripts/vrt_lanes.py durations ui-*/compare.log`.
Stale durations only affect balance, never coverage.

Each simulator job downloads the artifact ID published by its build
dependency. GitHub retains that output when only a downstream job is rerun.
The test products are retained for one day. If they expire, rerun the build job
and its dependents.

**VRT gate** selects the latest GitHub job for
each lane by its displayed name before looking up its result artifact. Update
the names in both `ci.yml` and `scripts/vrt_lanes.py` when renaming a lane.
Each selected job must have succeeded. On a partial rerun,
lanes that did not rerun can contribute their earlier successful result from
the same run and build. The receipt records each lane's original attempt. A
failed rerun or a missing or expired result cannot fall back to an earlier
pass. Lane artifacts are retained for 14 days.

All raw lane results must match the aggregate checkout, workflow run,
producer artifact ID, environment, and baseline hashes. The aggregate compares
every UI lane's `registered-tests.json` with the host lane's runtime inventory.
It recomputes every shard and requires the shards to cover the full UI bundle
exactly once. It also requires
the simulator matrix to succeed, including the PhotoKit phase and outcome
checks.

## Validation boundary

The xcresult parser uses real completed Xcode 26.4.1 JSON fixtures. Unfiltered
flat enumeration was captured after a matching Rust simulator build and normal
build-for-testing: 168 host and 61 UI method IDs. The adapter rejects disabled,
unknown, duplicate and malformed registrations. The fixture records schema and
IDs. For missing or unexpected tests, compare the UI lane's
`registered-tests.json` with the host lane's file from the same build. Only the
aggregate performs that cross-check. A standalone UI lane validates its own
selected IDs against its xcresult.

Complete native lane runs and aggregate CI acceptance remain separate gates.
Pure Python checks and enumeration alone do not establish native success.
