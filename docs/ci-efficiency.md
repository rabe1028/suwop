# CI and validation efficiency

Baseline: [successful run 38781173202](https://github.com/rabe1028/suwop/actions/runs/38781173202),
main `3417b0b`, 2026-10-16 JST. GitHub job timestamps show core 5m29s,
Apple 12m40s, integration 1m54s and VRT/PhotoKit 39m23s. Within the last
job, VRT took 34m08s and PhotoKit 4m44s. These are baseline observations,
not measurements of this change.

## Changes

- SHA-pinned Rust caching in each job retains dependency builds. Cache identity
  includes the job, OS/architecture, toolchain, Cargo inputs and Apple SDK
  environment. Workspace source is rebuilt; generated DTO checks still run.
- Full VRT and PhotoKit suites run on separate pinned macOS runners. Their
  device profiles and local locking remain unchanged. The existing `vrt`
  check succeeds only if both matrix legs succeed, including when another leg
  fails or is cancelled. Distinct artifact names retain both evidence sets.
  Parallelism removes the serial PhotoKit stage from the critical path when
  runner capacity is available, but uses an additional runner and cold setup.
- Explicit image acquisition retries only registry throttling, at most three
  attempts with 10s/20s waits. Other failures return immediately. Compose starts
  with `--pull never` after acquisition; test/fixture mutations are not retried.
  PR #33 job 116668677559 reported GHCR `immich-server` throttling; this was
  not evidence of a Docker Hub account quota.
- `make test-infra` exercises the validation runner and acquisition retries
  without Xcode, Rust compilation or a live server. It is also in `make test`.
- `scripts/lib/verify.py run --label check -- make check` stores full logs plus
  command, source fingerprint, selected environment, duration and exit status.
  It makes room for the new run in `.tools/verification/`, retaining 20 runs
  by default. `uv run --no-project python -m scripts.lib.verify prune --keep N`
  removes older completed runs without touching active or foreign directories.
  Copy evidence needed long-term elsewhere.
  `ci RUN_ID --expected-head SHA` provides compact exact-head CI snapshots.
  The helper does not cache test success, change hooks, or bypass gates.

The project skill in `.agents/skills/suwop-validation/SKILL.md` explains
focused iteration, final gates, bounded output, checkpoints and CI follow-up.
No global/plugin-owned instructions need modification.

## Measuring the result

Compare cold and warm successful runs on the same suite revision. Record
cache restore/save time, job execution time and queue time separately. New
tests in dependent PRs can increase runtime independently. All Rust debug
and release tests, the supported Apple target builds, bridge/sharing tests, full VRT
coverage and PhotoKit acceptance remain enabled. This change does not claim
device/iCloud acceptance or a measured token-reduction percentage.

The active PIN-write PR also edits `ci.yml` to add Immich 3.3.3 coverage.
When integrating the branches, retain both release checks and their evidence
upload along with the cache/pull changes; do not resolve by replacing the
whole workflow with either branch's version.

## Apple Silicon and cache follow-up

[Successful run 38864174445](https://github.com/rabe1028/suwop/actions/runs/38864174445)
on main `14e1bcc` provides a newer baseline after the Lance integration:

| Job | Observed cache | Observed build time |
| --- | --- | --- |
| ARM64 macOS release slice | Exact hit, 649 MB restored | Rust release: 1m30s |
| Apple host tests and apps | Exact hit, 101 MB restored | Rust test compilation: 12m37s; host FFI: 4m45s; whole job: 29m15s |
| Simulator VRT | Exact hit, 678 MB restored | Whole job: 45m32s, including simulator tests |

The Apple job ran `cargo clean` after testing (5.2 GiB removed), before the
cache action saved its result. A hit therefore restored downloads but did not
retain the compiled dependencies needed by the next run. It also fetched
LiteRT-LM sources and binary artifacts without a persistent Swift package cache.

Host tests now run in `apple-tests`, preserving their Rust dependency objects
under a fresh cache key. App packaging runs on a separate runner after the
host tests and release slices pass, avoiding concurrent storage of large debug
objects and app outputs on that runner. SwiftPM's shared repository and binary
download caches are keyed by OS, architecture and package inputs, and reused
across Apple jobs. These raw downloads are independent of the selected Xcode;
manifests, build state and app outputs are not cached. Per-workspace clones
are deliberately excluded: LiteRT-LM alone used 2.7 GiB in `.build/repositories`,
duplicating the shared cache. Xcode builds and native macOS tests also share
the same SourcePackages directory within each job.

Supported targets are ARM64 macOS, iOS devices and iOS simulators. The two
Intel release jobs and universal-library assembly have been removed. All
remaining slice revision/digest checks and existing test suites are retained.
New cache keys start cold; the runtime benefit still needs a successful warm
CI run. A cache hit does not remove simulator execution time.

## Critical-path split (2026-10)

Successful main runs 39049104153 and 39005354809 took 50–60 minutes. Two jobs
formed the critical path:

| Job | Time | Cause |
| --- | --- | --- |
| `simulator (vrt-ci-ui)` | 50–57m | 61 UI tests ran serially for 2,732s on one simulator |
| `core` | 33–39m | `cargo clean` then an uncached release build (24m21s); test execution took seconds |

Within the release build, `suwop-core` took about 17 minutes: Cargo built each
of its 35 `tests/*.rs` files as a separate optimized binary, each linking the
library and re-instantiating its generics.

Changes:

- UI tests run as three duration-balanced shards on separate macOS runners
  (see [VRT CI lanes](vrt-ci-lanes.md)). The aggregate still requires the
  shards to cover the registered UI bundle exactly once.
- `lint`, `core (debug)` and `core (release)` run in parallel with separate
  caches. The release job keeps its own dependency cache instead of cleaning
  the debug build, and Linux jobs use four Cargo jobs.
- Offline `suwop-core` integration tests are modules of one `tests/suite`
  binary. `immich_live` stays separate for `make integration`.
  `scripts/repo/check_architecture.py` rejects a suite file not declared in
  `suite/main.rs`, so a new test file cannot silently stop running.
- Only `main` saves Rust caches. On 2026-10-22 the repository held 11.0 GB
  of caches against the 10 GB limit: every PR merge ref saved its own
  650–750 MB caches, main's Rust caches had been evicted, and PR jobs such as
  the Apple release slices rebuilt dependencies cold (42 minutes instead of
  about 3). PRs now restore main's caches without writing their own.
- `make test-rust` runs tests with cargo-nextest (pinned in
  `mise.toml`, no retries) and doctests with `cargo test --doc`.
  `RUST_TEST_ARGS=--release` runs the release suite.

A local warm rebuild after touching `suwop-core` (Apple M-series,
`CARGO_BUILD_JOBS=4`, `cargo test --no-run`) took 159s → 110s for release and
24s → 21s for debug. Test binaries dropped from 37 to 7. These are local
measurements; hosted CI time still needs a successful warm run on main.

## macOS only where Apple tooling is required

macOS runners are limited to five concurrent jobs per account. PR #45 run
39756208393 (attempt 1) shows the effect: other branches' runs held the slots,
so its macOS jobs queued for 90–130 minutes and the run took 160 minutes.
Ten macOS jobs per run each set up Rust, SwiftPM and Xcode, and the same Rust
simulator library and VRT test bundle were built in every simulator lane.

The workflow now has these macOS jobs:

| Job | Runner | Work |
| --- | --- | --- |
| **Apple verify** | xcode-27 | Three ARM64 release slices, Rust-to-Swift bridge tests, iOS/macOS app builds, and macOS sharing/private media tests |
| **iOS test build** | xcode-27 | Rust simulator library and VRT/PhotoKit `build-for-testing`, once |
| **iOS UI 1–3**, **VRT + PhotoKit** | xcode-27 | UI shards, and host snapshots followed by PhotoKit acceptance. All four use prebuilt products |
| **Flow head** | xcode-27 | One basic or four full capture jobs use the shared iOS test products. Linux verifies the selected plan |
| **Flow base build and captures** | xcode-27 | One build and four capture jobs only when a same-repository PR requests comparison and needs uncached traces |

### Choosing the Apple checks

Ordinary app PRs run seven GitHub-hosted macOS jobs. The four existing
Simulator lanes still cover the full UI, snapshot and PhotoKit suites.
Monday at 03:17 JST the scheduled main run exercises all Flow profiles
without PR reuse. Plural Views, Surface, locked content, Live Photo, ordinary
selection and Apple scan paths also select full coverage on PRs.

Only Flow capture changes. The basic suite checks 59 arrivals in 12 paths
on `iphone-default-ja`, including source switching, description editing,
unhide and trash actions normally selected only in the English system locale.
Its trace digest is separate from the full Japanese profile.

Sensitive paths, UI view files, localization, build environment and test
infrastructure changes select the ten-job full suite automatically. See
[`apple_ci.py`](../scripts/repo/apple_ci.py) for the path rules. They are
heuristics. For layout or behavior changes outside those paths, request full
coverage in the PR body before opening the PR or pushing the next commit.

| Request | Effect |
| --- | --- |
| `[ci-full]` | All three profiles, 47 paths and 196 arrivals |
| `[flow-compare]` | Full suite and optional old-version comparison on a same-repository PR, up to five additional macOS jobs on a cache miss. The comparison also publishes one self-contained page per profile to GitHub Pull Request Artifacts; viewers must enable Feature preview > Pull Request Artifacts |
| Actions → CI → Run workflow | Full suite for the selected ref, useful before release and to refresh settled traces on main |

Editing a PR description alone does not trigger a run. Only the full suite
can populate the base trace cache. Every PR still checks all Flow definitions
and shard budgets on Linux. See the [capture budget](../tools/flowreview/docs/design.md).

The local `setup-ci` action owns tool setup and the main-only cache save policy.
Apple verify logs the macOS version and pinned Xcode 27.2 version. Its Rust
cache and separate weekly Swift compilation cache use the Xcode build and
all three SDK builds. It compiles the release slices with one Cargo invocation and retains
them before running the separately timed native checks. Main can save the
dependency cache after both the release build and the bridge tests succeed,
even if a later app build or native test fails. PRs restore existing caches.

Apple verify and iOS test build can start together. The three UI shards and
VRT + PhotoKit start after the simulator products are available. One workflow
can use up to five macOS allocations at once, subject to the account limit.

Work moved off macOS or removed from it:

- macOS no longer repeats the Rust test suite or the repository tool/hook
  tests; Linux runs them. The Swift tests still exercise the real Rust library.
- Simulator lanes no longer install Rust, restore Rust or SwiftPM caches
  (2.8 GB), or run XcodeGen or Xcode builds. They download about 160 MB of
  products and run `test-without-building -xctestrun`.
- The host-test and app-packaging jobs are one `apple` job.
- Swift lint runs on Linux (`swift-lint`) in the pinned `swift:6.2-noble`
  image, whose `libsourcekitdInProc` the dynamic SwiftLint build loads. Do not
  use `swiftlint-static` or a runner without SourceKit: it skips
  `custom_rules` and `statement_position` and still exits 0. With SourceKit,
  an injected `@unchecked Sendable` and a misplaced `else` failed on Linux
  exactly as on macOS, and the repository passed on both.

Kept on macOS deliberately:

- `swift test`: the package imports CoreGraphics, ImageIO,
  UniformTypeIdentifiers and LiteRT-LM's Apple binary, and its tests use
  AVFoundation, CoreMedia and CryptoKit. None of these exist on Linux.
- Rust Apple libraries. When this was measured, six dependencies compiled C
  (`blake3`, `lance-linalg`, `libsqlite3-sys`, `lz4-sys`, `ring`, `zstd-sys`)
  and `lance-arrow` needed Apple-only link stubs, so a Linux cross-build
  stopped. Schema 5 removed Lance; only `libsqlite3-sys` still compiles C. Zig
  can build it for iOS only by forcing its macOS libc headers onto iOS targets,
  which Zig does not support, and it would test a library built by a different
  C compiler than developers and releases use. Re-measure before revisiting.

## Change scope (2026-12)

Changes limited to flowreview documentation, the video-flow
pilot, or Markdown at the repository root or under `docs/` cannot change what
the app jobs build or test. Other Markdown can: the app targets bundle files
under `App/` as resources, and fixtures cite their README.

The **Change scope** job lists three sets of paths, and
`scripts/repo/ci_scope.py` decides whether any of them can affect the app:
what the merge commit changes on the pull request's base
(`git diff HEAD^1 HEAD`), what the merge commit holds that the default branch
does not (`git diff origin/main...HEAD`), which includes a lower layer's
change made after this layer branched, and what the pull request's head
changes since it left the default branch (`git diff origin/main...HEAD^2`).
The first catches a pull request that restores its base's app change to
main's version, which the other two cannot see. The third set
depends only on the head and the current default branch, so it still covers
the change that would reach main after a retarget, even on a rerun that
reuses the old merge commit. A rerun also reuses a merge commit whose base has
since moved, which a later merge can resolve differently, for example by
carrying an edit into a file that main moved under `App/`. The scope is
therefore trusted only while the merge commit's first parent is still the tip
of the base branch, and otherwise every app job runs.

On a main push the scope compares the previous and new trees. A merged
same-repository PR can supply the Apple results only when its latest CI run
for that head succeeded, Apple verify, iOS test build and VRT gate passed,
and the successful Flow merge job identifies the same Git tree and a
sufficient suite. Change scope reads GitHub job metadata with read permissions.
It does not import PR-built products on main. Direct app pushes, missing evidence,
tree mismatches, API errors and compiler-cache input changes run full Apple CI.
Reusing Apple results leaves Immich checks enabled for app changes.

When no file affects the app, the Immich, Apple verify and iOS jobs and their gates are
skipped, and the Linux lint and test jobs still run. A stacked pull request is
scoped together with every layer below it, so it runs the app jobs while a
lower layer that touches the app is unmerged, and a retargeted base cannot
hide a layer. The list of app-independent paths is short on purpose:
`Makefile`, `ci.yml`, `.github/actions`, `scripts/vrt/vrt.py` and the VRT
environment run the app jobs, because each one feeds them.

When Change scope succeeds and says `app=false`, every app job and both gates
skip. The step writes its output only after the whole pipeline succeeds, so a
diff that fails partway cannot leave a partial `app=false`. An empty diff, missing previous revision or manual run selects all checks.
Change scope is never skipped: a skipped or failed job skips every job below
it whose `if` has no status function, so while Change scope skipped pushes
(8211d24 to 97db615), every push to main skipped the four Simulator lanes and
failed the VRT gate. A failed Change scope job runs the app jobs whose `if`
names a status function, but the lanes skip for the same reason, so the VRT
gate fails and the run stays red until a rerun. Cancelling the workflow keeps
the app jobs that have not started from running; GitHub reports them as
skipped or cancelled. The Immich API and VRT gates are the
exception: their `if` uses `always()`, so unless Change scope succeeded and
disabled their checks, they can still run after a cancel, and they fail when a job
they check did not succeed.

Apple verify may depend on Change scope because only its job-level `if` reads
the result. `scripts/apple/apple-release-workflow.rb` still disables
release-slice reuse when anything else in the job mentions `needs`, since an
upstream output could reach the build.

## Resource metrics (2026-10)

Every job except the `vrt` aggregate runs `.github/actions/ci-metrics`. It
samples CPU, memory, swap, disk, network and the busiest processes in the
background (Linux `/proc` every 2s, macOS `top` frames) and uploads them as
`ci-metrics-<job>-<attempt>`. To see each step's use:

```sh
uv run --no-project python -m scripts.perf.ci_metrics RUN_ID [--attempt N]
```

The first warm run, [39895970992](https://github.com/rabe1028/suwop/actions/runs/39895970992),
took 35.4 minutes. The critical path was `apple-products` (7.9m), then
`simulator (vrt-ci-ui-1)` (27.1m).

| Finding | Evidence | Change |
| --- | --- | --- |
| UI lanes are latency-bound, not CPU-bound | 52–58% of 3 CPUs; `compare` took 1,454s and 1,276s of each lane | Three UI shards; the expected loads are 889, 887 and 889s for 68 tests |
| Spotlight competes with builds on 3-CPU macOS runners | `mds_stores`/`mdworker` took 50–80% of a core during `apple` builds (93–99% CPU) and cache restores | `sudo mdutil -a -i off` first in every macOS job |
| UI test time is mostly app idle waits | Of 2,662s of XCUITest activity, 31% was "Wait for app to idle" (471 waits over 1s, mean 1.5s). Explicit waits took about 1s each; none timed out | The VRT host disables UIKit animations when XCUITest launches it (not as a unit-test host). Locally, the 68 UI tests took 2,347s → 1,891s (−19.4%) and idle waits 759s → 329s. One test swiped down before its raster loaded and dismissed the sheet; it now waits for the loading spinner to disappear |
| Each lane enumerates the same products (32–50s) | Lane `enumerate` stages | Tried and reverted. Enumerating in `apple-products` beside the PhotoKit build first swapped with a stock simulator (13.4m, run 39919532380). With a slim simulator it still competed for the 3 CPUs (10.5m vs 7.3m, run 39925771974). That cost more than the ~40s each lane saved |
| Linux Rust jobs are CPU-bound | `core (release)` used 92% of 4 CPUs (`rustc`) | Already parallel and cached |
| macOS memory | About 6.9 of 7 GiB is in use, with no swapouts | None; file cache counts as used |

## Swift package cache removed (2026-10)

After #55 replaced LiteRT-LM with Core ML, the package has no external Swift
dependencies and no `Package.resolved`. The `cache-apple-packages` step still
restored about 2.8 GB of SwiftPM downloads in `apple` and `apple-products`
(about a minute each). Its main and PR copies took 5.7 GB of the 10 GB
repository cache limit. The step and its action are removed. Add a cache
again only if external packages return.

## UI test time (2026-12)

In run [48508518520](https://github.com/rabe1028/suwop/actions/runs/48508518520)
the 102 UI tests took 3,765s, and each iOS UI job took 25–28 minutes. About 3.6
minutes of every job is fixed: job setup and teardown (about a minute), the
I/O-bound slim simulator boot (about 113s) and xcodebuild start-up. On a
12-test sample, CI took 1.48 times as long as a local debug run.

| Finding | Evidence | Change |
| --- | --- | --- |
| XCTest's own waits re-check about 1s after they start | 12 sampled tests took 449.8s locally | `waitForExistence`, `waitForNonExistence` and predicate expectations use the polling helpers (`waitUntilPresent`, `waitUntilAbsent`, `waitUntil`): 401.7s (−10.7%) |
| An optimized build barely changes UI time | Release Rust and `-O` Swift: 394.3s (−1.8%) | None; lanes keep the debug build and its Rust assertions |
| Many standard and AX3 variants ran the same flow | 26 of 102 tests repeated a flow at the other text size or were covered by another test, about 1,030s of CI time | Removed. AX3 stays where its layout differs |
| A held drag still flings | `press(…thenHoldForDuration:)` still left about 1.8s of idle wait per drag and moved less, so the AX3 placement confirmation took 131s instead of 95s | Reverted |
| Long AX3 confirmation lists needed about 25 swipes of 3s each | 135s of idle waits in the placement and keep confirmations | `flingToward` drags at 10,000 px/s while the target is more than one fling away: 95 → 64s and 74 → 58s |
| Each test launch costs about 5.6s | Launch 0.75s, automation session 2.9s (it loads the accessibility bundles of the linked frameworks, including WebKit and MapKit), first idle 2s | Tests switch the running host's fixture (below) |
| Every UI lane enumerated the built bundle (about 68s) | Lane `enumerate` and `inventory` stages | UI lanes select from the committed durations alone ([VRT CI lanes](vrt-ci-lanes.md)) |

In run [48548553597](https://github.com/rabe1028/suwop/actions/runs/48548553597)
the remaining 76 UI tests took 2,230s, and the three UI jobs took 16.0, 15.4
and 17.4 minutes. Each job still spent 3.6–4.4 minutes outside the tests, which
leaves about 87s of tests in a five-minute job. Even if all 76 tests were as
short as the shortest on CI (8.0s, mostly the app launch), a job would take 6.9
minutes with three shards, 6.1 with four and 5.6 with five. The account runs at
most five macOS jobs, and Apple verify runs beside the lanes, so extra shards
would queue rather than finish sooner. The lanes stay at three, balanced with
that run's durations at about 744s each. VRT + PhotoKit (26 minutes in the same
run) is now the longest simulator job.

UI tests now start with `launch(fixture:)`. When the previous test left the host
in the foreground, the helper opens `suwop-vrt://launch` with
`XCUIDevice.shared.system.open` and the host rebuilds its whole view tree for the
new arguments. The switch takes 0.1–0.2s instead of about 6s, so only the first
test of a lane pays for a launch. `XCUIApplication.open(_:)` was measured too: it
sets up a new automation session for every URL and saved only about 1s. In run
[48725688165](https://github.com/rabe1028/suwop/actions/runs/48725688165)
each lane set up one automation session, the 76 UI tests took 1,479s instead
of 2,230s, and the three UI jobs took 10.2, 13.5 and 12.6 minutes. The lanes
were still balanced for launches (412, 548 and 519s of tests); the durations
from that run balance them at about 493s each. Each job still spends
3.3–4.3 minutes outside its tests, including a slim boot of 85–106s.

A reused process keeps what a relaunch cleared. Two `static let` flags kept the
first test's arguments, and hiding every non-fixture window on a switch also hid
the keyboard's system windows. Both failed tests until fixed. Fixtures read
`VRTLaunch.arguments` when they start, and the first query after a switch has to
wait, because the switch does not wait for a fixture's asynchronous start.

## Simulator boot (2026-12)

In run [48725688165](https://github.com/rabe1028/suwop/actions/runs/48725688165)
iOS UI 2 spent about 256s outside its tests: 17s of GitHub steps, 21s before the
first stage, a 101s slim boot, 65s from xcodebuild's start to the first test and
24s after the last one. The runner's three CPUs were 95% busy during the boot
and 99.9% busy before the first test; nothing swapped. Locally the same
xcodebuild spends about 8s before the first test and 0.3s after the last.

| Finding | Evidence | Change |
| --- | --- | --- |
| On CI the boot is bound by disk reads, not by the device's first-boot setup | Locally a first slim boot took 41–42s, the same device again 4s, and a new device given that device's data 6s. On CI, [#249](https://github.com/rabe1028/suwop/pull/249) gave new devices such a seed: slim took 49–87s against 70–115s without it. The four boots measured read 12.6–14.8GB each, with `kernel_task` the busiest process, and its time followed the runner's read rate: 115s at 129MB/s, 49s at 257MB/s | None. The seed removed only the first-boot migration, about 23s per lane, and #249 was closed |
| The image has no ready device of our type | The `xcode-27` image lists iPhone 17 and iPhone 18 Pro for iOS 27.2, not iPhone 17 Pro | None; another type would need new baselines |
| UI tests record the screen and delete it on success | `keepNever` with screenshots ran 10 sampled tests in 257.9 and 269.4s against 264.7s | None |
| Jobs wait for a macOS runner | From 06:00 to 07:10 all five macOS slots were busy for 46 minutes: main pushes used 192 runner-minutes, pull requests 170 and Flow review 91. UI 3 of run 48725688165 waited 38 minutes | Not changed here |

A local boot reuses a simulator runtime that is already in memory, so its time
does not predict CI, where every job starts on a new VM. The disk reads come
from the `ci-metrics` top samples (`Disks: … read` across the `slim` stage).
Measure a boot change there before building it. One runner was already busy
at job start (load average 137, 118MB of free memory, with Siri, Spotlight and
media analysis running); whether that memory pressure makes the boot re-read
pages was not measured.
