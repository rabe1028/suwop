# PR plan: SQLite-first Suwop (#246)

Goal: the owner's 100,000-asset library must not depend on device memory. SQLite becomes the source of truth, Swift becomes UI only, and Rust serves each Swift read pattern through a dedicated FFI query. `design.md` is the reference for every PR below.

## What changes

The catalog moves out of the in-memory `SavedLibrary` into SQLite tables owned by a new bottom crate, `suwop-catalog`. Workflows write through short transactions, and a stage that authorizes a native call exists only after its commit is acknowledged. Swift stops receiving the whole library. It reads pages through `suwop_query` and refetches only the windows a change touched. Apple freshness comes from PhotoKit persistent change tokens instead of a full rescan at every launch and change. The minimum OS becomes iOS 27 and macOS 27.

There is no transition period. Nothing runs the old path beside the new one: no mirror, no per-family flips, no debug flag, no legacy view, no runtime comparison of old and new results. The pure grouping and presence functions survive only as test oracles.

## Landing order

| PR | Title | Targets |
| --- | --- | --- |
| 0 | `build(apple): require iOS 27 and macOS 27` | `main` |
| 1 | `test(perf): measure catalog cost and PhotoKit changes at 10k and 100k` | `rewrite/sqlite-catalog` |
| 2 | `refactor(catalog): add the suwop-catalog crate and move catalog types down` | `rewrite/sqlite-catalog` |
| 3 | `feat(catalog): materialize unified photos incrementally` | `rewrite/sqlite-catalog` |
| 4 | `feat(gallery): serve a windowed grid from catalog queries in the performance host` | `rewrite/sqlite-catalog` |
| 5 | `feat(catalog): write journals, receipts and fences through attempt-bound stages` | `rewrite/sqlite-catalog` |
| 6 | `feat(query): serve every Swift read pattern from the catalog` | `rewrite/sqlite-catalog` |
| 7 | `refactor(core): make the catalog the store and remove the full-library path` | `rewrite/sqlite-catalog` |
| 8 | `feat(ui): render every screen from catalog windows` | `rewrite/sqlite-catalog` |
| 9 | `feat(apple): apply PhotoKit persistent changes and stream full scans` | `rewrite/sqlite-catalog` |
| 10 | `perf(refresh): ingest Immich and Amazon pages as they arrive` | `rewrite/sqlite-catalog` |
| 11 | `refactor(store): delete the v6 store and document the catalog` | `rewrite/sqlite-catalog` |
| Final | Merge `rewrite/sqlite-catalog` into `main` | `main` |

## Dependency graph

```
main:                    PR 0 ──► cut rewrite/sqlite-catalog from main
rewrite/sqlite-catalog:
  PR 1 ─┐
  PR 2 ─┴─► PR 3 ─┬─► PR 4 ─┐
                  └─► PR 5 ─┴─► PR 6 ─► PR 7 ─┬─► PR 8 ─► PR 9 ─┐
                                              └─► PR 10 ─────────┴─► PR 11 ─► merge into main
```

- PR 0 is independent of everything and lands on `main`. The integration branch is cut from `main` at e1990194 so PRs 1 and 2 start beside PR 0. `main` is merged into the integration branch as soon as PR 0 lands, and before PR 1 or PR 2 merges, so no PR on the integration branch carries code for older OS versions.
- PR 1 and PR 2 are independent and both branch from the integration branch's first commit.
- PR 3 waits for PR 1 (generator, census, baselines) and PR 2 (crate).
- PR 4 and PR 5 are independent and both wait for PR 3.
- PR 6 waits for PR 4 (query entry point) and PR 5 (tables).
- PR 7 waits for PR 6 and for PR 4's device gate to pass. No write path moves before the grid is measured at 100k on the iPhone.
- PR 8 waits for PR 7. PR 10 also waits only for PR 7 and runs beside PRs 8 and 9.
- PR 9 waits for PR 8 and for PR 1's PhotoKit spike result.
- PR 11 waits for PRs 8, 9 and 10.

### Files each PR may touch

| PR | Paths | Shared with a parallel PR |
| --- | --- | --- |
| 0 | `project.yml`, `Package.swift`, `scripts/apple/build-rust-apple.sh`, `scripts/apple/simulator_rust.py`, `.github/workflows/ci.yml`, the five files with OS branches (listed in PR 0), `README.md`, `docs/` | None |
| 1 | `scripts/perf/**`, `NativeAcceptance/GalleryPerformanceHost/**`, `NativeAcceptance/GalleryPerformanceUITests/**`, `NativeAcceptance/PhotoKitChangeSpike/**` (new), `project.yml` (spike target), `crates/suwop-ffi/src/lib.rs` (byte counter), `crates/suwop-core/src/synthetic.rs` (new), `crates/suwop-local-store/src/bin/{v6_fixture,closure_census}.rs` (new), `docs/perf/baseline-246.json` (new) | `crates/suwop-core/src/lib.rs` and `crates/suwop-core/Cargo.toml` with PR 2, additive lines only |
| 2 | `Cargo.toml`, `Cargo.lock`, `crates/suwop-catalog/{Cargo.toml,src/lib.rs,src/model.rs,src/unify.rs}`, `crates/suwop-core/Cargo.toml`, `crates/suwop-core/src/{lib.rs,domain.rs,display_catalog.rs}`, `crates/suwop-local-store/Cargo.toml`, `scripts/repo/check_architecture.py` | As PR 1 |
| 3 | `crates/suwop-catalog/src/{schema.sql,epoch.rs,pool.rs,tx.rs,assets.rs,scan.rs,materialize.rs,selection.rs,changes.rs,fixture.rs,lib.rs}`, `crates/suwop-catalog/schema.lock`, `crates/suwop-catalog/tests/**` | None |
| 4 | `crates/suwop-catalog/src/{browse.rs,lib.rs}`, `crates/suwop-core/src/query/{mod,gallery,sections,changes}.rs`, `crates/suwop-core/src/{session.rs,lib.rs}`, `crates/suwop-ffi/src/{lib.rs,query.rs,input_limits.rs}`, `Sources/CSuwop/include/suwop.h`, `Sources/SuwopShell/{LibraryQuery,PhotoWindow,WindowRegistry}.swift`, `Sources/SuwopShell/Generated/Types.swift` (generated), `Tests/SuwopShellTests/PhotoWindowTests.swift`, `App/WindowedPhotoGrid.swift`, `NativeAcceptance/GalleryPerformanceHost/**`, `project.yml` | `crates/suwop-catalog/src/lib.rs` with PR 5, module lines only |
| 5 | `crates/suwop-catalog/src/{fences,journal,receipts,stage,albums,trash,settings,recover,outbox,fixture,lib}.rs`, `crates/suwop-catalog/tests/**`, `crates/suwop-core/src/{journal_records.rs,lib.rs}`, `crates/suwop-core/tests/suite/{main.rs,catalog_fences.rs}` | As PR 4 |
| 6 | `crates/suwop-catalog/src/{browse,selection,organization}.rs`, `crates/suwop-core/src/query/{photo,albums,search,selection,transfers,trash,organization,library}.rs`, `crates/suwop-ffi/src/{query.rs,input_limits.rs}`, `Sources/SuwopShell/LibraryQuery.swift`, `Sources/SuwopShell/Generated/Types.swift`, `Tests/SuwopShellTests/LibraryQueryTests.swift`, `crates/suwop-core/tests/suite/{main.rs,queries.rs}`, `NativeAcceptance/GalleryPerformanceHost/**` | None |
| 7 | `crates/suwop-core/src/**`, `crates/suwop-core/tests/**`, `crates/suwop-ffi/src/**`, `crates/suwop-local-store/src/{api.rs,lib.rs}`, `Sources/SuwopShell/**` (full-view files deleted), `Tests/SuwopShellTests/**`, `scripts/migrate_tests_246.py` (new) | None |
| 8 | `App/**`, `VRT/UITests/**`, VRT baselines (re-recorded after review), `project.yml` | None with PR 10 |
| 9 | `App/{ApplePhotos,PhotoObserver,AppleShellPhotoEffects,LibraryModel}.swift`, `crates/suwop-core/src/{app.rs,apple_scan.rs,workflow.rs}` (Apple refresh functions only), `crates/suwop-catalog/src/scan.rs`, `Sources/SuwopShell/Generated/Types.swift`, `crates/suwop-core/tests/suite/{main.rs,apple_delta.rs}`, `NativeAcceptance/PhotoKitChangeSpike/**`, `VRT/UITests/**` | `crates/suwop-core/src/workflow.rs` with PR 10, different functions |
| 10 | `crates/suwop-core/src/{immich.rs,workflow.rs,workflow/amazon.rs,amazon*.rs}` (refresh functions only), `crates/suwop-core/tests/suite/{main.rs,workflow.rs,amazon.rs,refresh_stream.rs}`, `scripts/perf/**` (fake Immich server) | As PR 9 |
| 11 | `crates/suwop-local-store/src/{catalog.rs,catalog_rows.rs,catalog_assets.rs,save_measurement.rs,migration-v*.sql,bin/**}` (deleted), `crates/suwop-ffi/src/**`, `crates/suwop-core/src/**` (unreferenced public legacy items), `scripts/repo/check_catalog_structure.py` (new), `Makefile`, `docs/**`, `AGENTS.md`, `README.md` | None |

A shared file gets additive lines only. The second PR to land merges the integration branch tip before review.

## How every PR runs

- Codex (gpt-6.3-astra, medium effort, fast tier) implements each PR in its own worktree, branched from the tip of its target branch. Claude reviews the diff against `design.md` and this plan.
- Hosted CI runs on every pull request, whatever its base (verified `.github/workflows/ci.yml:3-6`). A PR merges only when the lanes its section marks as required are green on its head.
- `main` is merged into `rewrite/sqlite-catalog` after each landed PR. The integration branch is never rebased or force-pushed.
- The repository hooks run on every commit and push: `make lint` before a commit and `make test` before a push (verified `.githooks/pre-commit`, `.githooks/pre-push`). On macOS `make test` builds and tests the SwiftPM `SuwopShell` package and the external-import bundle. AGENTS.md forbids suppressing them, so these stay green in every PR.
- Lane names below are the hosted jobs. Rust lanes: Rust lint, Swift lint, Rust debug, Rust release, Immich 3.2.4, Immich 3.3.3, Immich API, dependency audit. App lanes: Apple verify, iOS test build, iOS UI 1, iOS UI 2, iOS UI 3, VRT + PhotoKit, VRT gate, Flow review.
- Only the app lanes may be red, and only from PR 7 until PR 8 restores them.
- Devices and versions: iPhone 14 Pro on iOS 27.2.1, Mac on macOS 27.0.1, simulators on the iOS 27.2 runtime pinned in `VRT/environment.json`. Local checks, hosted CI and device acceptance are reported separately, as AGENTS.md requires.
- Perf numbers come from at least five runs, reported as median and spread with the limiter named. A failing number stops the PR until it is explained.

## PR 0. `build(apple): require iOS 27 and macOS 27`

- [ ] **Depends on:** nothing. Targets `main`. `rewrite/sqlite-catalog` is cut after it merges.
- [ ] **Files:**
  - `Package.swift:16` becomes `.iOS("27.0"), .macOS("27.0")`.
  - Every `deploymentTarget` in `project.yml` (today `'17.0'`, `'14.0'` and `'26.4'`) becomes `'27.0'`.
  - `scripts/apple/build-rust-apple.sh:6-7` and `scripts/apple/simulator_rust.py:34` set `IPHONEOS_DEPLOYMENT_TARGET=27.0` and `MACOSX_DEPLOYMENT_TARGET=27.0`.
  - `.github/workflows/ci.yml:198`: `apple-verify` moves from `macos-15` to a macOS 27 runner, because a macOS 27 test bundle cannot run on macOS 15. The job logs `sw_vers` so the review can see the host version.
  - Dead branches deleted, keeping the iOS 27 path: `Sources/SuwopShell/NativeImageRenderer.swift:26`, `App/ApplePhotosCurrentMedia.swift:105`, `App/ExternalImportEffects.swift:151`, `App/MetadataLocationPicker.swift:27`, and `App/CurrentMediaMovie.swift:136`, `:148`, `:172` with its iOS 17 and macOS 14 compatibility backend at `:192-193`.
  - `README.md` and `docs/` wherever they state a minimum OS.
  - `VRT/Host/SnapshotHost.swift:91` (`@available(*, unavailable)`) is not an OS branch and stays.
- [ ] **Change:** the minimum OS becomes iOS 27 and macOS 27, and code for older versions is deleted.
- [ ] **Result you see:** the app builds only for iOS 27 and macOS 27, and no availability branch below 27 remains.
- [ ] **Unit:** `make check` passes on macOS 27.0.1. `rg -n '#available|@available' App Sources Tests VRT NativeAcceptance` lists only `VRT/Host/SnapshotHost.swift:91`. `rg -n 'deploymentTarget|DEPLOYMENT_TARGET|\.iOS\(|\.macOS\(' project.yml Package.swift scripts/apple` shows 27.0 on every line that sets a value.
- [ ] **Live:** on the iPhone 14 Pro with iOS 27.2.1 and on the Mac with macOS 27.0.1, drive each edited path once: open a photo (image renderer), play a current-media movie, import an external file, pick a metadata location, open a current-media item whose type is read. Pass: each completes without an error. The iOS UI lanes and `make vrt` pass on the iOS 27.2 simulator with no baseline change.
- [ ] **Perf:** metric is cold start to first tiles at 10k. Probe: `scripts/perf/gallery-performance.sh 10000` on the iOS 27.2 simulator. Baseline: `main` before this PR, five runs. Fails when the median regresses by more than 10% beyond the baseline spread.
- [ ] **Lanes required:** every lane.
- **Owner review before merge:** no interaction changes.

## PR 1. `test(perf): measure catalog cost and PhotoKit changes at 10k and 100k`

- [ ] **Depends on:** the integration branch cut. Independent of PR 2.
- [ ] **Split:** three PRs that run in parallel and share no file except `project.yml` (additive). 1a: `synthetic.rs`, `v6_fixture`, `closure_census`. 1b: device mode, probes, FFI byte counter, scenarios S1, S2 and S4, report gate. 1c: the PhotoKit spike and the native-memory probe. The device runs launch the hosts with `xcrun devicectl` and need no XCUITest, because XCUITest on the owner's iPhone stops at the "Enable UI Automation" passcode prompt. The hooks for S3 and S5 to S10 are added by the PR that first gates on each, not here.
- [ ] **Files:** the PR 1 row of the file table.
- [ ] **Change:** a measurement harness, the baselines from `main`, a PhotoKit spike and a closure census. No behavior change.
  - `crates/suwop-core/src/synthetic.rs` (feature `test-support`) generates seeded libraries and mutation scripts: Apple, Immich and Amazon mixes, shared checksums, stacks, bursts, same-name same-instant pairs, receipts and journals. `crates/suwop-local-store/src/bin/v6_fixture.rs` writes them as a v6 catalog for today's app.
  - `scripts/perf` gains a device mode, scenario hooks for S1 to S10 (`design.md` §9), `phys_footprint` sampling, the main-actor delay probe and an FFI byte counter.
  - `crates/suwop-local-store/src/bin/closure_census.rs` reads a v6 catalog with today's reader and reports the potential-edge closure sizes of §2.3 using the pure grouping functions.
  - `NativeAcceptance/PhotoKitChangeSpike` is a small host that records what PhotoKit reports.
- [ ] **Result you see:** `docs/perf/baseline-246.json` with `main`'s numbers, the spike report and the census.
- [ ] **Unit:** report-parser tests, including a missing metric that fails the run. Generator determinism: the same seed gives the same bytes. The census returns the expected sizes on a hand-built library with one known giant closure.
- [ ] **Live:**
  - PhotoKit spike on the iPhone 14 Pro with iOS 27.2.1, and the same on macOS 27.0.1. For each of insert, edit, favorite, hide, unhide and delete made in Photos, record whether `fetchPersistentChanges(since:)` lists the identifier and as which kind, and whether and how soon `photoLibraryPersistentChangesDidUpdate:` fires. Repeat under limited access. Pass: every cell of the report holds an observation. A missing hide or unhide, or a missing callback, is recorded with the fallback it triggers (`design.md` R4).
  - Native memory on the same iPhone: `phys_footprint` with today's observer and scanner holding their `PHFetchResult` at 10k and 100k, against a build with no retained fetch result.
  - Census on the synthetic 100k library and on a copy of the owner's real v6 catalog.
- [ ] **Perf:**
  - Metrics: S1, S2 and S4 as today's app runs them, today's first full generated scan and persist, and `synchronous=FULL` commit latency on the phone.
  - Probes: `scripts/perf/gallery-performance.sh` in device mode on the iPhone 14 Pro with iOS 27.2.1, and `scripts/perf/catalog_bench.py` on an M1 Max with macOS 27.0.1.
  - Baseline: this PR measures `main` at 10k and 100k, five runs each, on a quiet machine.
  - Fails when the harness cannot reproduce the grounding's 16.2 s index-checkpoint CPU within its spread on the M1 Max.
- [ ] **Lanes required:** every lane.
- **Owner review before merge:** no interaction changes. The owner sees the spike and census results, because they settle R3 and R4.

## PR 2. `refactor(catalog): add the suwop-catalog crate and move catalog types down`

- [ ] **Depends on:** the integration branch cut. Independent of PR 1.
- [ ] **Files:** the PR 2 row of the file table.
- [ ] **Change:** `StoredAsset`, `LibrarySnapshot`, `TransferReceipt`, the key types and the pure grouping functions (`domain::catalog`, `display_catalog::photos`) move into `suwop-catalog`. `suwop-core` re-exports them at the old paths. `scripts/repo/check_architecture.py` gains a rule that `suwop-core/Cargo.toml` never names `rusqlite`.
- [ ] **Result you see:** no behavior change. `suwop-core` builds on `suwop-catalog`.
- [ ] **Unit:** `make check` on macOS 27.0.1. `make check-generated` shows byte-identical Swift DTOs. The new architecture rule fails on a temporary copy of `suwop-core/Cargo.toml` that names `rusqlite` and passes on the real tree.
- [ ] **Live:** `make vrt` and the iOS UI lanes pass on the iOS 27.2 simulator with no baseline change. No runtime path changed, so this is the live check.
- [ ] **Perf:** metric is the transitive crate count from `cargo tree -e normal`. Baseline: the integration branch before this PR. Fails on any added crate. The PR body reports both counts, as AGENTS.md requires.
- [ ] **Lanes required:** every lane.
- **Owner review before merge:** no interaction changes.

## PR 3. `feat(catalog): materialize unified photos incrementally`

- [ ] **Depends on:** PR 1 and PR 2.
- [ ] **Files:** the PR 3 row of the file table.
- [ ] **Change:** the full `schema.sql` with `CATALOG_EPOCH` and `schema.lock`, the `Catalog` connection model (`design.md` §3.2), scope and asset writes, `begin_scan`, `scan_batch` and `finish_scan`, the closure repair of §2.3 with the seed fix and the closure counter, `selection::reconcile`, the presence split, and a fixture builder for snapshots and receipts. Library only. The app does not open it. This PR encodes OD-A, OD-B's columns and OD-E's recommendations.
- [ ] **Result you see:** in tests, a catalog filled by scans and mutations always has a `photo` table equal to the pure grouping function.
- [ ] **Unit:**
  - Oracle: 1,000 seeds × 200 events in the Rust release lane. Events are insert, delete, checksum change, receipt phase change, stack change, name or date change, fence on and off, and a new asset with no `photo_id` that shares keys with an existing photo. After every event, `photo` and `asset.photo_id` equal `unify::photos` over the whole library, IDs included.
  - Fire side of the oracle: removing the name edge from the closure, and removing the new-key seed, each make it fail. The test script asserts each injection applied exactly once before it reads the result.
  - Selection: a merge never selects the new member, a regrant never selects anything, and a partly selected or partly unauthorized photo loses its rows.
  - Presence: `presence(class(g), mask(g), flags(s)) == group_presence(g, snapshots(s))` over generated groups and scope states.
  - Epoch: a lower stored epoch resets the file, a higher one fails with `UNSUPPORTED_CATALOG_VERSION`, and a changed `schema.sql` without a new `schema.lock` line fails.
- [ ] **Live:** in the performance host on the iPhone 14 Pro with iOS 27.2.1, and as a process on macOS 27.0.1, ingest the synthetic 100k library through `scan_batch`, then apply 1,000 random favorites and fingerprint updates. Pass: `PRAGMA integrity_check` is clean, a rebuild of `photo` from scratch equals the stored table, and the largest closure counter is at most 5,000.
- [ ] **Perf:**
  - Metrics: 100k ingest time and peak footprint delta on the phone; p95 of one favorite upsert with its repair and commit.
  - Probes: the performance host on the iPhone 14 Pro with iOS 27.2.1; `catalog_bench.py` on macOS 27.0.1.
  - Baseline from PR 1: `main`'s first full Apple scan and persist at 100k, and one persist (16.2 s CPU on the M1 Max).
  - Fails when ingest takes over 10 s or adds over 64 MiB on the phone, or the favorite p95 exceeds 15 ms on the phone.
- [ ] **Lanes required:** every lane.
- **Owner review before merge:** no interaction changes. The PR body restates OD-A, OD-B and OD-E as encoded.

## PR 4. `feat(gallery): serve a windowed grid from catalog queries in the performance host`

- [ ] **Depends on:** PR 3 and PR 1. Independent of PR 5.
- [ ] **Files:** the PR 4 row of the file table.
- [ ] **Change:** `suwop_query` with `GalleryLayout`, `DateSections`, `GalleryPage`, `PhotoTiles`, `PositionOf` and `WindowDelta`, the `SessionSnapshot`, the Swift `LibraryQuery`, `PhotoWindow` and `WindowRegistry`, and `App/WindowedPhotoGrid.swift`. The grid uses `onScrollTargetVisibilityChange` and `onScrollGeometryChange` (`design.md` §4.1). The performance host shows the grid over a seeded target catalog. The app's own grid is unchanged. This PR encodes OD-D.
- [ ] **Result you see:** on the iPhone, the performance host scrolls 100,000 photos from SQLite.
- [ ] **Unit:**
  - Rust: on seeded 10k catalogs, each query's rows equal a reference computed from the requirement, by filtering and sorting `unify::photos` output per spec, filter, sort and grouping. Pages are stable for one `seq`.
  - `WindowDelta` returns `Unchanged`, `Rows` and `Layout` for the change kinds that should produce each, with a fire-side case for each.
  - `GalleryLayout` has the same size at 10k and 100k. A response over 256 KiB fails the call.
  - Swift (macOS 27.0.1): `PhotoWindow` keeps at most 16 pages, and a page with a stale `seq` is dropped and triggers a layout refetch.
- [ ] **Live:** the performance host on the iPhone 14 Pro with iOS 27.2.1 and the 100k seeded catalog. Fling from top to bottom, jump with the scrubber to a 2010 section and back, then favorite one visible photo from a debug control. Pass: no placeholder stays visible more than 250 ms after scrolling stops, nothing jumps after the layout refetch, and the favorited tile updates through `WindowDelta::Rows`. Repeat the fling on macOS 27.0.1.
- [ ] **Perf:**
  - Metrics: main-actor delay probe p95 and maximum during the fling; `GalleryPage` p95 end to end; layout plus first section page; footprint at 100k minus 10k.
  - Probe: `gallery-performance.sh` device mode on the iPhone 14 Pro with iOS 27.2.1.
  - Baseline from PR 1: `main`'s grid at 10k and 100k on the same phone.
  - Fails when the probe's p95 exceeds 16 ms or any sample exceeds 100 ms, the page p95 exceeds 16 ms, layout plus first page exceeds 150 ms, or the footprint delta exceeds 24 MiB. A failure switches the grid in this PR to a `UICollectionView` host behind the same `PhotoWindow` (R2), and the run repeats.
- [ ] **Lanes required:** every lane.
- **Owner review before merge:** yes. This PR sets the grid's scrolling model: placeholders, section paging and the scrubber. The owner reviews the device recording.

## PR 5. `feat(catalog): write journals, receipts and fences through attempt-bound stages`

- [ ] **Depends on:** PR 3. Independent of PR 4.
- [ ] **Files:** the PR 5 row of the file table.
- [ ] **Change:** the rest of the write API (`design.md` §3.3): receipts, journals with names and references, fences including the conditional Immich visibility fence, albums, trash, connections, `kv` and session tables. Stages with attempt IDs (§3.4), `recover_open` (§5.3), the journal validators as constraints and in-transaction checks (§5.2), and the outbox in the asset transaction. `crates/suwop-core/src/journal_records.rs` implements `JournalRecord` for every family's record type. Library only. This PR encodes OD-F.
- [ ] **Result you see:** in tests, every state family can be written, staged and recovered through the catalog.
- [ ] **Unit:**
  - Faults for every stage kind. A `Rejected` commit mints no `DurableStage`. An `Unknown` commit whose row landed with this attempt mints one. An `Unknown` commit whose row did not land mints none. An `Unknown` commit where another attempt's row sits in the expected phase and revision mints none. That last case is the defect in candidate C, shown failing on its old rule first.
  - Recovery: a `DeletingSource` receipt becomes `DeletionUncertain` and is never reissued. Each family's in-flight phases move to their recovery phases.
  - Validators: each check in `design.md` §5.2 has a violating write that returns `Rejected` and a valid write that commits, including a duplicate ID across families and a second closure of one historical step.
  - Fences: eligibility derived from rows equals `ContentAccess::new` (`can_operate`, `can_present`) over 1,000 generated libraries, including Immich visibility witnesses with the scope Full and not Full.
  - Outbox: a fault at commit leaves neither the asset change nor its job.
- [ ] **Live:** on macOS 27.0.1, a harness process writes stages of every kind in a loop and is killed with SIGKILL at 200 random points. Each reopen runs `recover_open`. Pass: `PRAGMA integrity_check` is clean, no `DeletingSource` survives a reopen, and every stage row has its attempt ID.
- [ ] **Perf:**
  - Metrics: p95 of one stage commit with `synchronous=FULL`; `recover_open` at 100k with 50 in-flight rows.
  - Probes: the performance host on the iPhone 14 Pro with iOS 27.2.1; `catalog_bench.py` on macOS 27.0.1.
  - Baseline from PR 1: `main`'s `persist_stage` at 100k, a whole-library persist.
  - Fails when the stage commit p95 exceeds 20 ms or `recover_open` exceeds 50 ms on the phone.
- [ ] **Lanes required:** every lane.
- **Owner review before merge:** no interaction changes.

## PR 6. `feat(query): serve every Swift read pattern from the catalog`

- [ ] **Depends on:** PR 4 and PR 5.
- [ ] **Files:** the PR 6 row of the file table.
- [ ] **Change:** every remaining query in `design.md` §4.3, the selection writes as catalog functions, and the matching `LibraryQuery` methods. Nothing in the app calls them yet. This PR encodes OD-B's predicates and OD-G.
- [ ] **Result you see:** each Swift read pattern has a tested query.
- [ ] **Unit:** each query runs on a fixture catalog, and its expected result comes from the requirement.
  - `PhotoDetail` fields per photo. Album members appear once at their first position.
  - The picker offers exact keys. Fire side: a photo whose other copy is already a member still offers this copy.
  - Semantic hits are per asset with `limit` 1 to 100.
  - Receipts carry move blockers keyed by receipt ID. Transfer targets are library-wide.
  - With the gate closed, names, counts, badges and text come from presentable members only. Fire side: a search for a name that only a gated Apple member has returns nothing.
  - `SelectAll` is `Stale` after a change that touches its window and accepted after one that does not.
  - Every query respects its size cap.
- [ ] **Live:** the performance host on the iPhone 14 Pro with iOS 27.2.1 issues every query against the seeded 100k catalog and logs decoded results. Pass: every reply decodes in Swift, none exceeds 256 KiB, and the semantic query returns at most `limit` rows. The SwiftPM decode tests pass on macOS 27.0.1.
- [ ] **Perf:**
  - Metrics: p95 at 100k of `PhotoDetail`, `ViewerPage`, `Albums`, the picker layout, the text-search layout, semantic hit resolution, `OrganizationPlaces` and `Receipts`.
  - Probes: `catalog_bench.py` on macOS 27.0.1; the performance host on the iPhone 14 Pro with iOS 27.2.1.
  - Baseline from PR 1: `main`'s full-view publish and Swift decode at 100k, which every read pays today.
  - Fails on the phone when `PhotoDetail` or `ViewerPage` exceeds 5 ms, `Albums` 10 ms, organization 80 ms, or the text-search layout 150 ms. A text-search failure adds the FTS5 trigram index in this PR (A5) and reruns.
- [ ] **Lanes required:** every lane.
- **Owner review before merge:** no interaction changes in the app yet.

## PR 7. `refactor(core): make the catalog the store and remove the full-library path`

- [ ] **Depends on:** PR 6, and PR 4's device gate passed.
- [ ] **Files:** the PR 7 row of the file table.
- [ ] **Change:** `Model` and `Runtime` hold the `Catalog`. Every workflow reads and writes through transactions, including the Move of `design.md` §3.5 and the stage table of §5.1. `Persist`, `PersistIfCurrent`, `ReadState`, `ReadStateVersioned`, `Model.state`, the `state` fields of `Event::Progress` and `Event::Finished`, the full `ViewModel` catalog fields, `compact.rs` and FFI actions 18, 25, 26 and 27 are removed.
  - Swift: `RustRuntime` opens with `suwop_open`. `LocalStore` loses `read` and `persist`. `CompactLibraryWire.swift`, `LibraryPresentationIndex.swift`, `LibraryPresentationRevision.swift` and `TimelineSectionCache.swift` are deleted with their tests. The 27 bridge-test files read through `LibraryQuery`.
  - Tests move to `CatalogFixture` and `TestLibrary` through `scripts/migrate_tests_246.py` (`design.md` §8.3). `SavedLibrary` is deleted.
  - Families that only reconcile old data are dropped where their owning module confirms it (§8.1).
  - The private `Model` fields are audited against §1, with each field's bound recorded in the PR body.
- [ ] **Result you see:** the core runs on SQLite. Rust and SwiftPM tests pass. The Xcode app does not build until PR 8.
- [ ] **Unit:**
  - Every Rust test. The script compares `#[test]` counts per file with the pre-PR tree, and every drop is listed with its reason.
  - Crash injection at every commit of Copy and Move: after reopen, a `DeletingSource` receipt is `DeletionUncertain` and no deletion effect is issued.
  - A stage-order mutation per family must fail a test.
  - Former `Persist`-ordering tests inspect the catalog when the fake shell receives the external effect.
  - The SwiftPM bridge tests pass through `LibraryQuery`.
  - `rg` finds no `ShellOperation::Persist`, `PersistIfCurrent`, `ReadState`, `ReadStateVersioned` or `SavedLibrary` in `crates`, `Sources` or `Tests`.
- [ ] **Live:** `make integration` against real Immich 3.2.4 and 3.3.3 servers covers refresh, upload, visibility and Live writes. `make test` passes on macOS 27.0.1, which runs the real FFI through the SwiftPM bridge tests. Pass: both green.
- [ ] **Perf:**
  - Metrics: process CPU of one favorite toggle and one index checkpoint at 100k; core start at 100k and the number of asset rows it reads.
  - Probe: `catalog_bench.py` with the fake shell on macOS 27.0.1 (M1 Max). The app cannot run in this PR.
  - Baseline from PR 1: 16.2 s per checkpoint and 21.1 s startup CPU on `main`.
  - Fails when a favorite exceeds 50 ms CPU, a checkpoint 30 ms, or core start reads any asset row or takes over 100 ms.
- [ ] **Lanes required:** the Rust lanes and the local hooks. **Allowed red:** the app lanes (Apple verify, iOS test build, iOS UI 1 to 3, VRT + PhotoKit, VRT gate, Flow review). PR 8 restores them.
- **Owner review before merge:** no visible change, because the app does not build in this PR.

## PR 8. `feat(ui): render every screen from catalog windows`

- [ ] **Depends on:** PR 7.
- [ ] **Files:** the PR 8 row of the file table.
- [ ] **Change:** every screen reads through `LibraryQuery`, `PhotoWindow` and `WindowRegistry`: gallery, grid, viewer, detail and preview-source menu, albums, picker, collections, text and semantic search, selection and selection actions, organization, transfers, trash, Apple trash, visibility and histories, connections. `App/PhotoGrid.swift` is replaced by `WindowedPhotoGrid`. `EffectBatch` and `AppleShellLocalState` lose their storage cases. Swift precaches the 32-tile blocks around the viewport within retained pages (OD-H, revised 2026-12-16). This PR encodes OD-C and OD-H.
- [ ] **Result you see:** the app builds again and shows the library from SQLite at any size.
- [ ] **Unit:** Swift tests on macOS 27.0.1. `WindowRegistry` routes `Unchanged`, `Rows` and `Layout` to the right windows. The selection summary follows selection events. The viewer cursor survives deletion of the current photo.
- [ ] **Live:**
  - On the iPhone 14 Pro with iOS 27.2.1, with the synthetic 100k library and with the owner's real library after a rescan: S1, S2, S3, S4 and S7 of `design.md` §9. Pass: done predicates 1 to 5 hold for those scenarios.
  - The iOS UI lanes and `make vrt` on the iOS 27.2 simulator. Pass: diffs appear only where OD-B and OD-C predict, and they are re-recorded with `make vrt-record` after the owner reviews them. CI never records.
- [ ] **Perf:**
  - Metrics: S1 first tiles, S2 main-actor delay, S4 tap to updated tile, footprint at 100k minus 10k.
  - Probe: `gallery-performance.sh` device mode on the iPhone 14 Pro with iOS 27.2.1.
  - Baseline from PR 1: the same scenarios on `main`.
  - Fails when S1 exceeds 400 ms, the delay p95 exceeds 16 ms or any sample exceeds 100 ms, S4 exceeds 100 ms tap to tile, or the footprint delta exceeds 48 MiB.
- [ ] **Lanes required:** every lane.
- **Owner review before merge:** yes. Grid paging, the scrubber, tie order (OD-C), derived fields under the Apple gate (OD-B), the stale select-all reply and per-asset semantic results are visible here.

## PR 9. `feat(apple): apply PhotoKit persistent changes and stream full scans`

- [ ] **Depends on:** PR 8, and PR 1's spike result.
- [ ] **Files:** the PR 9 row of the file table.
- [ ] **Change:** `design.md` §6.2. `AppleChanges`, `AppleScanOpen`, `AppleScanNext` and `AppleScanClose` replace `AppleScan`. The token lives in `scope.change_token` and is written by the last delta transaction. Check points are launch, return to the foreground and the iOS 27 persistent-changes observer. If the PR 1 spike recorded a gap, the matching fallback from R4 is built here instead. The streamed full scan runs on fallback. `ApplePhotosStore.knownAssets`, `AppleScanPreview`, per-asset FFI action 3 calls and the observer's retained fetch result are deleted. Background refresh through `BGTaskScheduler` stays a follow-up. This PR encodes OD-I.
- [ ] **Result you see:** Apple photos appear at launch without a scan when nothing changed, and edits made in Photos appear within seconds.
- [ ] **Unit:**
  - `Unchanged` opens the gate without a scan.
  - A delta applies `absent` before inserts. Only the last transaction stores the token. Fire side: a fault at the last commit leaves the old token, and the next check converges.
  - Each `FullRequired` reason runs a full scan with the gate closed and the `scan_seen` reveal.
  - An updated identifier that the non-hidden fetch does not return is removed. Fire side: the same fixture with the removal disabled fails.
  - An authorization change closes the gate.
- [ ] **Live:**
  - On the iPhone 14 Pro with iOS 27.2.1: S1 with an unchanged token, S8, S9, S10, and a full scan under limited access. Pass: done predicate 6 holds. The S1 trace has no `AppleScanOpen`. Under limited access only the granted assets appear.
  - S9 on macOS 27.0.1, with the same pass predicate.
  - The PhotoKit acceptance lane on the iOS 27.2 simulator passes. Native acceptance is reported apart from local checks.
- [ ] **Perf:**
  - Metrics: the Apple check at launch with an unchanged token; S8 time to apply 100 changes; S10 peak footprint delta; idle footprint at 100k minus 10k.
  - Probes: `gallery-performance.sh` device mode and the spike host, on the iPhone 14 Pro with iOS 27.2.1.
  - Baseline from PR 1: `main`'s full rescan at launch and after a change, and the observer's retained fetch-result footprint.
  - Fails when the check exceeds 20 ms, S8 exceeds 1 s, S10 adds over 64 MiB, or the idle delta exceeds 24 MiB.
- [ ] **Lanes required:** every lane.
- **Owner review before merge:** yes. When Apple photos appear at launch and how edits made in Photos show up both change.

## PR 10. `perf(refresh): ingest Immich and Amazon pages as they arrive`

- [ ] **Depends on:** PR 7. Runs beside PRs 8 and 9.
- [ ] **Files:** the PR 10 row of the file table.
- [ ] **Change:** `design.md` §6.3. Each Immich and Amazon listing page goes into `scan_batch` as it arrives. Parent and companion lookups read the catalog. The partial-library clones every 512 records and the whole-snapshot `replace` are gone.
- [ ] **Result you see:** a 100k refresh holds one page in memory.
- [ ] **Unit:**
  - Fake provider pages: a duplicated page writes nothing the second time.
  - An interrupted refresh leaves its committed batches, and the next refresh converges.
  - Terminal markers and total checks reject an incomplete listing as Full.
  - A failed refresh marks the scope unavailable in the session.
  - A parent or companion is found through the catalog.
- [ ] **Live:**
  - `make integration` against real Immich 3.2.4 and 3.3.3.
  - The Amazon acceptance bundle on macOS 27.0.1.
  - S6 on the iPhone 14 Pro with iOS 27.2.1 against the owner's Immich server, once PR 8 has landed.
  - Pass: all green, and S6 shows the 100 changes.
- [ ] **Perf:**
  - Metrics: peak footprint delta, Rust CPU and WAL growth for a 100k refresh, both unchanged and with 100 changes.
  - Probe: `catalog_bench.py` with a fake Immich HTTP server serving 100k records, on macOS 27.0.1.
  - Baseline from PR 1: `main`'s 100k refresh, which holds the whole snapshot.
  - Fails when the peak delta exceeds 64 MiB, the Rust CPU exceeds 4 s, or an unchanged refresh grows the WAL by more than 5 MiB.
- [ ] **Lanes required:** the Rust lanes and the local hooks. The app lanes are required once PR 8 has landed.
- **Owner review before merge:** no interaction changes.

## PR 11. `refactor(store): delete the v6 store and document the catalog`

- [ ] **Depends on:** PRs 8, 9 and 10.
- [ ] **Files:** the PR 11 row of the file table.
- [ ] **Change:** delete what no longer has a caller. That covers the catalog half of `suwop-local-store`, `migration-v1.sql` to `migration-v6.sql` and the rest of §8.1's list, the PR 1 v6 tools, the remaining public legacy items in `suwop-core` and `suwop-ffi`, and the catalog commands of actions 15 and 29. `scripts/repo/check_catalog_structure.py` turns done predicate 8 into a `make lint` rule. `docs/architecture.md`, `docs/local-analysis-store.md`, `docs/performance.md`, `AGENTS.md` and `README.md` describe the catalog.
- [ ] **Result you see:** no code for the v6 store or the full view remains, and the docs match the code.
- [ ] **Unit:** `make check` on macOS 27.0.1. The structure rule fails on a fixture tree that holds a `Persist` variant and passes on the real tree.
- [ ] **Live:**
  - The full done-predicate run: S1 to S10 on the iPhone 14 Pro with iOS 27.2.1 at 10k, at 100k and on the owner's real library.
  - S1, S4 and S9 on macOS 27.0.1.
  - The UI lanes and `make vrt` on the iOS 27.2 simulator.
  - Pass: every predicate in `design.md` §9.
- [ ] **Perf:** every done-predicate metric against the PR 1 baselines, on the same devices and versions. Fails on any threshold in `design.md` §9.
- [ ] **Lanes required:** every lane.
- **Owner review before merge:** no new interaction. The owner receives the done-predicate report.

## Final. Merge `rewrite/sqlite-catalog` into `main`

- [ ] `main` is merged into the integration branch, and the merge head passes `make check`, `make apple-build`, `make vrt`, `make integration`, the iOS UI lanes and every hosted lane.
- [ ] The device acceptance from PR 11 holds for this head. If `main` brought changes after PR 11, S1, S4, S8 and S9 run again on the iPhone 14 Pro with iOS 27.2.1 and S9 on macOS 27.0.1.
- [ ] The report keeps local checks, hosted CI and device acceptance separate.
- **Owner review before merge:** yes. This is the release of the rewrite to `main`.
