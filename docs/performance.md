# Library performance

Keep HTTP concurrency at most 32. Fetch completion must not be required for
search, thumbnails or previews. A partial snapshot remains Limited and cannot
authorize transfer or deletion.

## Capture real behavior

The native app emits Instruments signposts in subsystem `jp.rabe1028.suwop`,
category `Performance`. Capture **Time Profiler** and **Points of Interest**:
HTTP/native effects, Rust response resolution, full snapshot generation, UI
publication, thumbnail and preview loading have intervals. A 250 ms main-actor
probe records scheduling delay and emits a warning above 100 ms. This measures
UI scheduling responsiveness, not display-frame rate.

Set `SUWOP_PERFORMANCE_TRACE` to an absolute local JSON path when launching a
diagnostic app. The app exports a bounded Perfetto/Chrome trace every ten seconds
and after effect processing. Open it in a local trace viewer. No collector,
network exporter, endpoint, API key, photo identifier, filename or image content
is included. Instruments recordings can contain process/environment details;
keep real-library recordings local and inspect before sharing.

```sh
uv run --no-project python -m scripts.perf.performance_report after.json \
  --before before.json --max-ui-delay-p95-ms 100 --max-preview-p95-ms 1000
```

Missing requested metrics and truncated traces fail the report. The preview
threshold is an initial diagnostic target, not a promise for remote cold-cache
images. Retain p95, maximum and over-100ms counts, not only average throughput.
Overlapping spans must not be added together as elapsed time.

`previewRequest` and `thumbnailRequest` include authority checks, cache lookup,
loading and final validation. `imageAuthority` isolates authority checks;
`previewImage` and `thumbnail` measure the loading portion only. Use
`--max-preview-request-p95-ms` to gate the complete request. These still end
before SwiftUI paints the image, so retain screenshot evidence.

`snapshotRuntime` measures view generation and decoding inside the RustRuntime
actor. The outer `snapshot` also includes waiting for that actor and publishing
the view; `publish` measures the latter. Compare these nested intervals to locate
waiting versus processing. `snapshotBridge` covers the synchronous Rust call and
FFI output copy (including the Rust registry lock wait); `snapshotDecode` covers typed Swift JSON decoding. Both use the
same monotonic clock as `snapshotRuntime`, without exporting catalog contents.
`snapshotPrepare` measures the wait for window refreshes and summary queries
after publication.
Trace exports are written in capture order. Use
`--max-snapshot-runtime-p95-ms` for a scenario-specific full snapshot latency gate;
a fast component alone cannot satisfy it.

## Keep the bars still

The system builds every item of a toolbar menu before it is opened, and builds the
bars again when the view that owns them is evaluated, when one of their buttons
changes, and when another scroll view appears below them. Each time costs tens of
milliseconds on the main thread. `InteractiveGallery` therefore does not observe the
model, `LibraryFollower` passes on one value when it changes, menus show no running
counts, and the grid keeps its scroll view when other photos take over.

On iOS the two menus above the library are `OnDemandMenu`s, which ask for their entries
when they open. As plain `Menu`s they held the first frame for 130 ms, delayed the first
photo by 160 ms and kept about 5 MB, or 100 KB per item. A `Menu` inside a view costs
nothing until it opens.

Compare launches by starting two builds in turn on one simulator. The difference between
runs of `make gallery-performance` hides 100 ms on a busy machine.

To look for such work, sample the Release host and compare the samples below
`UIKitToolbarStrategy` and `UIKitMenuButton`. Do not rely on `equatable()`:
SwiftUI ignores a conformance that is isolated to the main actor, and evaluates
everything until it has prepared the comparison in the background.

## Compare

Use the same machine, Swift/Rust optimization settings, server, fixture size,
network and warm/cold-cache state. Record first usable results, completed
records per second, time until a selected preview is visible, UI scheduling
delay, and memory. Exercise search, scroll, preview and return during retrieval.
Trace thumbnail/preview completion establishes load latency; retain screenshots
to separately establish that the image actually rendered.

`LibraryPerformanceTests` compares old linear lookup and indexed lookup on the
same 50,000-key dataset and checks that progress does not invalidate the gallery.
`EffectBatchTests` holds one request open while testing slot refill, the 32-slot
limit and native-effect barriers. Local benchmark gains are not whole-sync gains.
Run the normal correctness and VRT gates as well.

## Do not list photos to count or place them

`Browse` can walk every photo that matches, but an answer rarely needs the walk:

- A window without sections takes its size from `Browse::flat_total`.
- An outline takes its periods and its kinds from one pass, `Browse::kinds`.
- The viewer finds the place of a photo in the whole timeline with `Browse::timeline_position`.
- `instr` rejects most names before `GLOB` checks where a word begins.

The three methods return `None` where they cannot answer, for example during a scan, and the
caller walks. `catalog_bench.py` with 100,000 photos on an Apple Silicon Mac, median of five
p95 values in milliseconds:

| Query | Walk | Now |
|---|---:|---:|
| Photos an album can take | 80 | 19 |
| A year | 31 | 8 |
| Outline of a search | 31 | 13 |
| Outline of the library | 21 | 12 |
| A name | 13 | 7 |

Reading only the first photos of a window before counting the rest was slower for large
albums and for matches that begin late in the library, so a window still opens with both.

## SQLite catalog acceptance

Use the [device scenarios and thresholds](sqlite-catalog/design.md#9-done-predicate)
with the exact build, operating system, library size and access level recorded.
The ordinary query response limit is 256 KiB. Apple scan pages carry at most
256 records and the bridge limits each page reply to 512 KiB. The benchmark
generates one page at a time. The perf build samples SQLite commits in
`suwop-repository` at the writer connection.

iOS and macOS builds enable `apple-history` by default in `suwop-ffi`.
S2 samples main actor
delay every 16 ms. Do not pool results with older 5 ms traces. Use
`cargo build -p suwop-ffi --no-default-features` to compare full scans. An unchanged-token launch
must avoid `AppleScanOpen`. A simulator pass does not establish S1, S8 or S9
on the target phone or Mac. Retain five runs per scenario and report the spread.

The self-driven generated catalog run (`bash scripts/perf/gallery-performance.sh
--runs 1 10000`) also enables `apple-history` explicitly.
It checks the persisted synthetic token on S1, S2 and S4 and rejects a full
rescan. An imported benchmark store must have the matching generated token.
This measures the Rust path and provides no evidence about PhotoKit history.
S2 measures end-to-end page queries during the scroll, including the wait
to resume on the main actor. The ungrouped grid creates only rows around
the viewport, using the known tile size to represent offscreen space.
Variable-height date groups keep scroll targets. Native image look-ahead
uses 32-tile blocks around the viewport within the cached metadata pages.
The UI benchmark below uses the default full-scan path.

## Generated native Gallery benchmark

From a Suwop checkout with the pinned tools, Xcode and Simulator runtime in
`VRT/environment.json`, run the opt-in benchmark on Apple Silicon.

```sh
uv run --no-project python -m scripts.lib.verify run --label gallery-performance -- make gallery-performance
```

The driver builds the Release Swift host and Release Rust simulator slice.
The Rust target and locked Cargo dependencies must already be available
locally. For one independent run, replace `make gallery-performance` with
`bash scripts/perf/gallery-performance.sh 10000` or
`bash scripts/perf/gallery-performance.sh 100000`. It archives its Rust simulator slice and
restores the checkout’s prior XCFramework after the run. It waits for a fresh
Simulator of the pinned device type to finish booting before XCTest runs.
The driver shuts down that Simulator at the end. Each size launches the app
in a fresh process on the same Simulator. Run it without competing
builds or Simulator tests for results intended for comparison.

The app generates distinct Apple-provider records with fixed capture dates
and streams a full scan with 32 records initially and up to 256 per page. The fixture
generates two in-memory rasters. It feeds those replies through the existing
native effect seams into the real `RustRuntime`, `LibraryModel`, and
`GalleryView`. PhotoKit, Immich, credentials and network are outside this
scenario. The app writes to a dedicated on-disk SQLite catalog. Every page
commits and updates the progress count. The grid refreshes after the first
page, whenever the visible inventory roughly doubles and at completion. Swift image preparation and app-owned cache limits are active.
The shared synthetic raster per image size makes pixel verification
reproducible and limits the workload represented by the image pipeline.

XCTest waits for the first thumbnail raster, checks the exact full catalog
count and initial order, opens and closes the first preview, types a name
query with three matching records, then returns to the library and changes
the full catalog to oldest-first. It checks visible order using real grid
positions. Four PNG screenshots back the thumbnail, preview, search and sort
observations. A two-pixel color check on each screenshot identifies the
generated raster. The XCTest timings include input delivery, accessibility
queries, polling and screenshot capture. The first raster is an observed
upper bound. The partial preview can complete before XCTest reaches the
screen, so the report records the size of the first published view separately.
The trace also measures from the typed query to the end of its only page read,
and from the sort selection to the end of its app publication.

Look under `DerivedData/GalleryPerformance/run.*` for each size's app and test
timelines, raw trace, summarized trace, screenshots, and `Test.xcresult`.
`report.json` ties successful cases to the checkout fingerprint, host
executable and Rust archive hashes, simulator, Xcode, OS, machine and
compiler settings. The app-process peak RSS uses
`getrusage(RUSAGE_SELF).ru_maxrss` in bytes as documented by Darwin
`getrusage(2)`. RSS covers the whole app process through the final sample,
including fixture creation. The isolated fixture-generation interval ends
before the timed Rust initialization and refresh. Scan reply handoff, input
encoding and Rust integration remain part of the refresh. The trace splits
the later snapshot bridge, typed Swift decoding, presentation preparation
and publication. The trace includes main-actor probe p95, maximum and
over-100 ms count. `CADisplayLink` records main-thread callback intervals
from the timed scenario start, capped at 100,000 intervals with the cap
reported explicitly. These intervals measure callback scheduling. They do not
establish composited frames per second or physical-device performance.

The driver has completion watchdogs and checks that the required evidence
exists. The benchmark defines no performance thresholds. Regular VRT,
hosted CI, physical-device memory and real-library acceptance run separately.

### Scroll during an Apple scan

For a separate stress measurement, launch the iOS gallery performance host
with `SUWOP_BENCH_SCENARIO=scanS2`, `SUWOP_BENCH_PHOTOS=100000` and a fresh
`SUWOP_BENCH_RUN` directory. This uses generated scan pages and the regular
16 ms scroll driver while the catalog grows. Generate scan pages on a
separate actor, like the PhotoKit cursor. Keep this distinction in mind when
comparing with older traces that synthesized records on the main actor. The scan trial stops after the
scroll gesture, since its final tile is still moving. Settled S2 still requires
the last tile to appear. Report page and main-actor
latencies from `scrollStart` through the earlier of `scanClose` and
`scrollEnd`. Verify that the trace includes page requests in that interval.
Keep this measurement separate from the settled S2 run.
