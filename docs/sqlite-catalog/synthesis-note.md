# Synthesis note for #246

Goal: the owner's 100,000-asset library must not depend on device memory. SQLite becomes the source of truth, Swift becomes UI only, and Rust serves each Swift read pattern through a dedicated FFI query.

The outputs are `design.md` and `plan.md` in this folder. Every code citation kept in them was checked against `main` at 9579ad2, and every SDK citation against Xcode 27.2.

## Base: candidate C (Fable)

All three candidates agree on the core design: hybrid Crux with storage as a direct Rust API, a materialized `photo` table, session availability as a query-time gate, dedicated bounded queries, change-sequence invalidation, and no second analysis copy. C is the base for four reasons.

- **The store boundary.** C has the clearest boundary. `suwop-catalog` is a bottom crate, and core cannot name `rusqlite`.
- **Invalidation.** Rust decides per window whether a change matters (`WindowDelta`). That fits "Swift is UI only" better than shipping change masks for Swift to interpret.
- **Search.** C keeps exact `instr` matching and adds a trigram index only if a measurement fails.
- **No migration.** C already wrote the epoch-reset rule that the owner later adopted.

C's two serious defects were fixable by grafts. A's strengths (the attempt-bound permit, the disk-backed closure) could be grafted onto C. C's simplicity could not be grafted onto A without removing A's rank machinery.

## Owner decisions made during this synthesis

The owner made these decisions. They override parts of the brief and of every candidate.

1. **No data migration.** The app is not in real use, and a fresh catalog plus a rescan is acceptable. C's `CATALOG_EPOCH` rule is the plan (`design.md` §8.1).
2. **No transition period.** C's mirror (dual writes into v6 and the target), its per-family write flips, B's legacy full view, debug-flag paths and differential runtime asserts are all dropped. The old path is replaced directly on one integration branch, `rewrite/sqlite-catalog`. Each PR targets it and is verified by its own unit tests, the oracle tests and the live and perf checks that make sense at that point. The pure grouping functions stay only as test oracles. The final merge into `main` passes every gate plus the device acceptance (`design.md` §8.2, `plan.md`).
3. **Apple freshness uses PhotoKit persistent change tokens**, following the Immich iOS app, instead of a full rescan at every launch and change. The token is stored in `scope.change_token`, committed with the delta it covers. The full streamed scan is the fallback. A device verification step is in PR 1 and PR 9 (`design.md` §6.2). This settles C's OD-1 and B's D2.
4. **The minimum OS is iOS 27 and macOS 27.** An early PR on `main` raises the targets and deletes dead availability branches before the integration branch is cut. Every live and device box names the OS version.

## The cross-judge's verdict and where we disagree

The judge (OpenAI, who also wrote A) chose A as the base and scored A 25, C 17, B 15.

We agree with these findings and folded each into the design:

- C loads a closure as a `Vec` with no measured bound, and its layout sends every section header in one response.
- C's unknown-commit rule mints a stage from `rev` and phase alone. C's metadata row dropped the durable `SubmittedUnknown` intent.
- C's closure seed misses a new asset with no `photo_id`. C's selection rule omitted "authorized". C's move blockers belonged to receipts, not photos.
- A's semantic search changed the per-asset result to per-photo.
- B's picker excluded whole photos instead of exact keys.
- B's presence split and its early device grid spike are worth keeping.
- Native PhotoKit memory is unmeasured in all three.

We disagree in four places.

- **Base choice.** The judge rated A highest on bounded memory and safety but also called its rank subsystem overbuilt before measurement. We take the opposite trade. A's two strongest pieces are separable and grafted here: the attempt-bound permit as a required mechanism, the disk-backed union-find as a measured fallback. Its AVL rank trees and prepared query tables are the machinery we least want before a measurement shows anchors fail.
- **Criterion 4 (landable sequence).** The judge marked C down for keeping a mirror from PR 2 to PR 9. The owner's rule removed transition paths from every candidate, so that deduction no longer separates them.
- **Criterion 1 (bounded memory) for C.** Both deductions are now addressed. The closure has a measured limit with a defined fallback (graft 5). Section headers come in pages (graft 6).
- **The judge's privacy note on C's B2** asked that derived fields be protected under the gate. We went further than the brief's example. Flags are also taken from presentable members, because a flag filter's total is a count (`design.md` §2.4, OD-B).

The judge also missed one finding. B's risk R6 is real and applies to C. The Immich visibility fence reads session scope access and the current asset witness (verified `immich_visibility.rs:388-427`), so it cannot be derived from its journal record alone. `design.md` adds conditional fence rows with a recomputed `satisfied` bit.

## Grafts and fixes, with sources

| # | Graft or fix | Source | Where in `design.md` |
| --- | --- | --- | --- |
| 1 | Attempt-bound durable stages. A unique `attempt_id` on every authorizing stage row. A stage is minted only from a successful commit, or after `Unknown` from a fresh read that finds this exact attempt. The exact binding check (`workflow/journal.rs:68-75`), the stop on an unacknowledged save (`workflow.rs:1786-1790`) and the final epoch check (`provider.rs:311-321`) are kept. Single use, never rebuilt after restart | A §5, judge on C | §3.4 |
| 2 | Move keeps every check: trash on both ends (`workflow.rs:1760-1764`), content on both ends (`:1766-1767`), fresh verification of both ends (`:1773-1777`), uncertain-source fence, rechecks inside the `DeletingSource` transaction. Written out in full | Judge on B and C, A §5 for the in-transaction recheck | §3.5 |
| 3 | Each journal family keeps its durable phases. Metadata records `SubmittedUnknown` before the provider mutation (`workflow/metadata_extended.rs:71-83`). The Live validator runs inside the write transaction | Judge on C | §5.1, §5.2 |
| 3a | Refinement of graft 3. `validate_library` enforces one ID namespace across five families and history-wide reference rules (`immich_live_writes/validate.rs:11-43`, `references.rs:45`, `:61`), so "in-flight rows only" would not preserve it. Those parts become unique indexes (`journal_name`, `journal_discharge`). Loaded rows stay bounded by the records written, their references and operations in flight | Found during verification | §2.2, §5.2 |
| 4 | Closure seeding with old and new edge keys of every touched asset, so a new asset with no `photo_id` pulls in its candidates. The potential-edge closure includes ambiguous name candidates (`display_catalog.rs:53-58`, `:79-88`) | Judge on C. A §2 and C §2.3 agree | §2.3 |
| 5 | Largest-closure census on the synthetic and the owner's real library in PR 1, a counter in PR 3, a 5,000-asset limit, and A's disk-backed union-find as the plan only above it | C R3, A §2 | §2.3, R3 |
| 6 | Paged date sections (`DateSections { spec, grouping, after, limit }`). A constant-size `WindowLayout`. Anchors as C defines them | A §4 | §4.2, §4.3 |
| 7 | Selection counts only when every member is selected and authorized (`gallery_selection.rs:35-39`). A merge or regrant never selects new keys | Judge on C | §2.3 |
| 8 | The album picker excludes exact member keys, not whole photos (`albums.rs:223-232`) | Judge on B | §4.3 |
| 9 | Move blockers are keyed by receipt ID (`app.rs:2099`). `transfer_targets` is library-wide (`app.rs:1430`). Both moved out of photo detail into `Receipts` and `TransferTargets` | Judge on B and C | §4.3 |
| 10 | Semantic search stays per asset: engine cap 100 (`engine.rs:239`), Swift default 20 (`LocalStore.swift:123`), one row per hit (`SemanticSearchView.swift:74`). Grouping by photo is OD-G | Judge on A | §4.3, OD-G |
| 11 | The fields that may derive from a gated Apple member are named precisely. Only the sort key may. Names, badges, counts, flag filters and text may not. Listed as OD-B | Judge on C B2 | §2.4, OD-B |
| 12 | Presence split equality test, `presence(class, mask, flags) == group_presence(g, snapshots)`, in PR 3 | B §2.3 | §2.3, `plan.md` PR 3 |
| 13 | The windowed grid is measured at 100k on the iPhone before any write path moves. The fallback is a `UICollectionView` host behind `PhotoWindow`, triggered by the scroll gate | B PR 2 | R2, `plan.md` PR 4 |
| 14 | Native memory is an open measurement. PR 1 measures the retained `PHFetchResult` of the scanner and the observer (`App/ApplePhotos.swift:88`, `App/PhotoObserver.swift:107`) at 10k and 100k. The done predicate counts PhotoKit's allocations | Judge §4 | §7, §9 predicate 1 |
| 15 | No data migration. One `schema.sql`, `CATALOG_EPOCH` with `schema.lock`, and the deletion list. The mirror is dropped entirely, which goes further than the brief | C "If no data migration is needed", owner rules | §8.1 |
| 16 | Analysis connection ownership. C left it unspecified how the analysis engine reaches the database. It keeps its own connection for analysis tables and reads `asset(pk, analysis_id, revision)`. The outbox runs in the asset transaction | Found during verification, B §3.2 | §2.5, §3.1 |
| 17 | A `Moved` receipt replaces only the receipt row, as today (`workflow/journal.rs:172-180`). C's extra source-row removal on `Moved` was a behavior change and is dropped | Found during verification | §3.5 |
| 18 | Conditional Immich visibility fence with a recomputed `satisfied` bit | B R6, verified `immich_visibility.rs:388-427` | §2.4 |
| 19 | The pre-push hook runs `make test`, which builds and tests SwiftPM `SuwopShell` (`.githooks/pre-push`, `Makefile`). Only Xcode app lanes may be red, and the core switch must port the 27 SwiftPM bridge-test files itself | Found during verification | §8.2, `plan.md` PR 7 |
| 20 | The architecture lint forbids the bare word `Catalog` in Swift (`scripts/repo/check_architecture.py:8`). The Swift client is named `LibraryQuery` | Found during verification | §4.1 |
| 21 | `apple-verify` runs on `macos-15` (`ci.yml:198`) and cannot run macOS 27 test bundles. PR 0 moves it to a macOS 27 runner | Found during verification | `plan.md` PR 0 |
| 22 | iOS 27 APIs that simplify the design. `registerPersistentChangesObserver:` (`PHPhotoLibrary.h:53-55`, `:152-164`, iOS 27 and macOS 27) replaces both the retained-fetch-result observer and a timer poll. `onScrollTargetVisibilityChange` and `onScrollGeometryChange` (SwiftUI swiftinterface `:6349`, `:17699`, iOS 18) drive the windowed grid without availability branches | Owner rule 7, verified in the Xcode 27.2 SDK | §4.1, §6.2 |
| 23 | Hidden-asset gap in the Immich approach. An updated identifier that the non-hidden fetch does not return is removed, matching today's full-scan sweep of hidden assets (`App/ApplePhotos.swift:84`) | Coordinator's Immich reading | §6.2 |
| 24 | Stale select-all returns `Stale` (`gallery_selection.rs:64-65`) | A §4 | §4.3 |

## What was rejected, and why

- **A's augmented AVL rank trees and prepared query tables.** They add a second ordering structure that must agree with SQL, built before any measurement shows that keyset anchors fail. The judge called them overbuilt too.
- **A's v6 shadow migration, B's chunked v6 importer and backup (D9), and the v6 importer as a fixture builder.** All are preservation machinery. The owner rule removes data migration.
- **C's mirror with per-family flips, B's O(N) legacy view, debug-flag paths, differential runtime asserts.** The owner rule removes the transition period.
- **C's `legacy::import` and a test-only `SavedLibrary` with `dump`.** That would keep a whole-library shape alive in tests and invite whole-library assertions. Tests build catalogs with `CatalogFixture` through the public write API and assert rows and queries (`design.md` §8.3).
- **B's `ResultIndex` cache.** Its memory is N/512 per cached query. Paged sections with anchors reach the same positions without it.
- **B's FTS5 trigram index as the primary text search (D5).** It changes substring semantics for short tokens. C's `instr` keeps exact behavior, and the trigram index is the measured fallback.
- **B's per-asset index commit.** Each commit is an fsync. C's 20-asset checkpoint keeps the same crash loss bound (at most 19 hashes) with fewer commits.
- **B's D3, Swift owning the Apple revision string.** Its risk was invalidating stored fingerprints across an upgrade. With an epoch reset every fingerprint is recomputed anyway, so today's split stays and no decision is needed.
- **A's persisted `change_log`, `analysis_identity` registry and selection-set tables.** An in-memory ring of 64 change sets, today's analysis keys and one session `selection` table cover the same needs.
- **C's OD-1 as an open decision, and a 60 s timer poll as the primary trigger.** The owner settled tokens. On iOS 27 the persistent-changes observer is the precise trigger. The poll remains only as the R4 fallback.
- **Grouping semantic hits by photo, and persisting preview preferences.** These are behavior changes. They are listed as OD-G and OD-F with parity recommended, not made silently.
