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

The host lane enumerates the entire built scheme. Each UI lane enumerates the UI
target using `-only-testing:SuwopVRTUI`. The `select` stage derives the whole
host bundle or one shard of the UI bundle. Shards are assigned longest-first from the measured seconds in
`VRT/ui-test-durations.json`; a test missing from that file counts as the
median, so new tests are always selected exactly once. Each lane must execute
exactly its selected IDs once, pass with zero skips, and retain the pinned
device/configuration. A lane report always says `full_suite_passed: false`.

The host job uses two simulators on the same runner. Whole test classes stay on
one simulator, with the screenshot classes on the first device. Each worker's
XCResult must match the simulator that passed its profile verification.
The two inventories must cover the full host bundle exactly once, and a
capture from the secondary simulator fails validation. PhotoKit
acceptance starts after confirmed simulator teardown, even if a comparison
failed. To run the same host partition locally, set `SUWOP_VRT_HOST_WORKERS=2`
for `make vrt-ci-host`. The next two-worker run reclaims a remaining worker
from the same checkout before creating a fresh one.

UI tests dominate VRT time (61 tests took 2,732s serially in run
39049104153), so three shards run on separate macOS runners. The host lane runner
then runs `make apple-native-test` with the same products. PhotoKit service
changes therefore always follow that runner's screenshot comparisons. When tests are added
or change cost, refresh the durations from every UI shard's `compare.log`:
`uv run --no-project python -m scripts.vrt.vrt_lanes durations ui-*/compare.log`.
Stale durations only affect balance, never coverage.

Each simulator job downloads the artifact ID published by its build
dependency. GitHub retains that output when only a downstream job is rerun.
The test products are retained for one day. If they expire, rerun the build job
and its dependents.

**VRT gate** selects the latest GitHub job for
each lane by its displayed name before looking up its result artifact. Update
the names in both `ci.yml` and `scripts/vrt/vrt_lanes.py` when renaming a lane.
Each selected job must have succeeded. On a partial rerun,
lanes that did not rerun can contribute their earlier successful result from
the same run and build. The receipt records each lane's original attempt. A
failed rerun or a missing or expired result cannot fall back to an earlier
pass. Lane artifacts are retained for 14 days.

All raw lane results must match the aggregate checkout, workflow run,
producer artifact ID, environment, and baseline hashes. The aggregate
recomputes every shard from its registered inventory and durations. Each UI lane
must agree with the host lane's independent full enumeration, and the union of
executed IDs must cover the full UI bundle exactly once. The aggregate requires
the simulator matrix to succeed, including the PhotoKit phase and outcome
checks.

## Validation boundary

The xcresult parser uses real completed Xcode 26.4.1 JSON fixtures. Unfiltered
flat enumeration was captured after a matching Rust simulator build and normal
build-for-testing and contains 168 host and 61 UI method IDs. The adapter rejects
disabled, unknown, duplicate and malformed registrations. Each lane enumerates
the relevant targets in its current build.

Complete native lane runs and aggregate CI acceptance remain separate gates.
Pure Python checks and enumeration alone do not establish native success.
