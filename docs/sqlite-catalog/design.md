# SQLite-first Suwop: synthesized design (#246)

Goal: the owner's 100,000-asset library must not depend on device memory. SQLite becomes the source of truth, Swift becomes UI only, and Rust serves each Swift read pattern through a dedicated FFI query.

This design is checked against `main` at 9579ad2 and the Xcode 27.2 SDK. Base: candidate C, with the grafts and fixes listed in `synthesis-note.md`.

Labels. **Verified** means read in the code or SDK at the cited line. **Measured** means a number from a run. **Estimate** means no run has produced it yet. **Decision** means this document chooses. **Owner rule** means the owner fixed it. **OD-x** is an owner decision in §11, settled on its recommendation.

Owner rules in force:

1. Swift is UI only. Rust owns all data management and serves one FFI query per Swift read pattern.
2. Only iOS API access justifies logic in Swift. Unclear splits are owner decisions (§11).
3. Network stays as today. Rust builds requests, URLSession sends them.
4. No data migration. A fresh catalog plus a rescan is acceptable (§8.1).
5. No transition period. The `SavedLibrary`/`Persist`/full-view path is replaced, never run alongside. Work lands on one integration branch (§8.2, `plan.md`).
6. Apple freshness uses PhotoKit persistent change tokens checked at launch, at foreground and on change. A full streamed scan is the fallback (§6.2).
7. The minimum OS is iOS 27 and macOS 27. Verification runs on an iPhone 14 Pro with iOS 27.2.1, a Mac with macOS 27.0.1, and iOS 27.2 simulators. No code or text exists for older OS versions.

The design in one paragraph. A new bottom crate `suwop-catalog` owns every catalog table and all catalog SQL. Assets are typed rows. Unified photos are a materialized `photo` table that each write transaction repairs for the assets it touched, using today's pure grouping functions on a closed set. Journals are one JSON row per record with extracted phases, fences and attempt IDs. `suwop-core` keeps Crux for external effects only. Workflows call the catalog directly through short synchronous transactions, and a stage that authorizes a native call exists only after its commit is acknowledged. Swift reads through `suwop_query`, a second FFI entry point on pooled read connections, and learns what to refetch from a change sequence number returned with every core call. Apple freshness comes from a persistent change token stored in the catalog.

## 1. Ownership

One owner per piece of state. "Bound" is what the owner may hold in memory in steady state.

| State today | Owner in the target | In-memory bound |
| --- | --- | --- |
| Catalog assets (`snapshots[].assets`) | SQLite `asset`, `asset_resource` | One ingest batch (512) or one query page (512 rows) |
| Snapshot headers (`access`, `scanned_at`) | SQLite `scope` for the last completed scan and the Apple change token. Rust `SessionAccess` for this session | Number of scopes |
| Unified photos (`display_catalog::photos`) | SQLite `photo`, `asset.photo_id`, `photo_text`, `photo_stat` | One dirty closure during repair (§2.3), capped by R3 |
| Albums and collections | SQLite `album_scope`, `album`, `album_member` | One page of members |
| Receipts | SQLite `receipt` (evidence JSON, attempt ID), `receipt_member` | The receipts one workflow touches |
| Trash snapshot | SQLite `trash_item`. `verified` lives in `SessionAccess` | One page |
| `pending_trash`, `pending_apple_trash` | SQLite `journal` and `fence` rows | The records of one workflow |
| Journal families: `external_imports`, `metadata_operations`, `immich_live_operations`, `immich_live_unstarted_closures`, `immich_live_legacy_reconciliations`, `amazon_uploads`, `immich_visibility_operations`, `protected_entries`, `apple_visibility_operations`, `pending_edit_pastes`, `pending_uploads`, `upload_intents` | SQLite `journal` (one row per record) plus `fence`, `journal_name`, `journal_ref` | The records one workflow writes, the rows they reference, or one history page |
| `metadata_intent_holds`, `protection.denied`, `immich_visibility.denied`, `live_placement.held` | SQLite `fence` rows with `session = 1`, deleted at open | None |
| Connections, names, `apple_scope`, `edit_clipboard`, settings | SQLite `connection` and `kv`. Rust `Roster` is a write-through cache | Number of connections |
| Credentials | Keychain, referenced by credential ID | None |
| Immich `Session`, generations, `WriteGate`, `busy`, `status`, `error` | Rust `Model` | Constant |
| Private session models (`immich_locked`, `protection`, `immich_archive`, `ordinary_selected`, people pages) | Rust `Model`. PR 7 audits each field. A collection keyed by asset that a select-all or a scope listing can fill moves to a session table | The PR 7 audit records each field's bound |
| Analysis outbox and vector index | SQLite analysis tables, unchanged. The `assets` projection table is dropped (§2.5) | One job batch (32) |
| Gallery selection | SQLite `selection` (session table) | None. Swift holds a count |
| Preview preferences | SQLite `preview_preference` (session table, OD-F) | None |
| Browser options, grouping, album candidate key, organization reference | Swift UI state, sent with each query as `WindowSpec` | Constant |
| View state (`ViewModel`) | `ShellView`, a bounded Crux view with status, prompts, roster and private session views. Catalog-shaped data reaches Swift only through queries | Connections plus open prompts |
| Rows on screen | Swift `PhotoWindow` page cache | 16 pages of 256 tiles per open window |
| Thumbnail and preview rasters | Swift `NSCache`, `PHCachingImageManager` | Count-limited caches, unchanged |
| `apple_scan_preview` (32 provisional assets) | Deleted. During a full scan `scan_seen` reveals assets batch by batch | None |
| `ApplePhotosStore.knownAssets` (verified `App/ApplePhotos.swift:112`) | Deleted. Readers use the `AssetRecord { key }` query | None |
| `PhotoObserver` before-state `PHFetchResult` of every asset (verified `App/PhotoObserver.swift:107`, `:179-187`) | Deleted. The iOS 27 persistent-changes observer needs no fetch result (§6.2) | None |
| Apple change token | SQLite `scope.change_token`, committed with the delta it covers | One token |

## 2. Schema

### 2.1 Data shapes first

```rust
// crates/suwop-catalog/src/model.rs. Moved from suwop-core/src/domain.rs, re-exported at the old paths.
pub struct AssetPk(i64);            // asset.pk
pub struct PhotoId(i64);            // photo.id = MIN(member asset.pk)
pub struct ScopeId(i64);
pub struct ChangeSeq(u64);          // one per committed write transaction, process-local
pub struct RowRev(i64);             // optimistic version of one journal, receipt or kv row
pub struct AttemptId([u8; 16]);     // random, minted once per stage write (§3.4)
pub struct ChangeToken(Vec<u8>);    // archived PHPersistentChangeToken, opaque to Rust
pub struct Sha1([u8; 20]);
pub struct Versioned<T> { pub rev: RowRev, pub value: T }

pub struct AssetRow { pub pk: AssetPk, pub scope: ScopeId, pub photo: Option<PhotoId>, pub asset: StoredAsset,
	pub eligible: bool, pub operate_blocks: u32 }
pub struct PhotoRow { pub id: PhotoId, pub members: Vec<AssetRow>, pub class: PresenceClass, pub preview: AssetPk,
	pub sort_instant: Option<f64>, pub flags: PhotoFlags, pub ungated_flags: PhotoFlags }
```

`PhotoId` is the smallest member `asset.pk`. It is a pure function of membership, so a rebuild from scratch and the incremental path produce the same table, and the oracle (§2.3) compares them row for row.

`StoredAsset`, `LibrarySnapshot`, `TransferReceipt` and each journal family's record type stay. `LibrarySnapshot` remains the input type of the pure grouping functions. `SavedLibrary` does not survive, in production or in tests (§8.3).

### 2.2 DDL

One file, `crates/suwop-catalog/src/schema.sql`, applied whole to a fresh database. Its only version is `CATALOG_EPOCH` (§8.1). Provider codes are 0 Apple, 1 Immich, 2 Amazon. Enum columns store the Rust discriminant.

```sql
CREATE TABLE scope (
	id INTEGER PRIMARY KEY,
	bit INTEGER NOT NULL UNIQUE CHECK(bit BETWEEN 0 AND 62),  -- position in photo.scope_mask, lowest free
	provider INTEGER NOT NULL CHECK(provider IN (0,1,2)),
	name TEXT NOT NULL,                       -- AssetKey.scope
	access INTEGER NOT NULL,                  -- ScanAccess of the last completed scan
	scanned_at REAL,
	incomplete_assets INTEGER NOT NULL DEFAULT 0,  -- assets with fingerprints_complete = 0, kept by triggers
	change_token BLOB,                        -- Apple: token of the last applied persistent change (§6.2)
	UNIQUE(provider, name)
);

CREATE TABLE asset (
	pk INTEGER PRIMARY KEY,
	scope_id INTEGER NOT NULL REFERENCES scope(id) ON DELETE CASCADE,
	native_id TEXT NOT NULL,                  -- AssetKey.asset_id
	revision TEXT NOT NULL,
	name TEXT NOT NULL,
	captured_at REAL, modified_at REAL,
	is_favorite INTEGER NOT NULL,
	latitude REAL, longitude REAL,
	inventory_complete INTEGER NOT NULL, is_offline INTEGER NOT NULL,
	deletion_blockers TEXT NOT NULL DEFAULT '[]',   -- JSON array of display strings
	apple_visibility INTEGER NOT NULL DEFAULT 0,
	immich_visibility INTEGER, immich_parent_revision TEXT,
	immich_stack INTEGER NOT NULL DEFAULT 0, stack_id TEXT, stack_primary TEXT, stack_count INTEGER,
	-- derived in the same transaction as the source columns
	scan_hash INTEGER NOT NULL,               -- first 8 bytes of SHA-256 over the scan-visible fields
	fingerprints_complete INTEGER NOT NULL,
	content_signature BLOB,                   -- SHA-256 over sorted (role, sha1, bytes) of originals, NULL unless complete
	geo_cell INTEGER,                         -- organization place cell, NULL without a location
	description TEXT,                         -- current metadata description
	duplicate_in_scan INTEGER NOT NULL DEFAULT 0,
	hard_blocks INTEGER NOT NULL DEFAULT 0,   -- fence rows that always hide (§2.4)
	soft_blocks INTEGER NOT NULL DEFAULT 0,   -- fence rows that hide unless a presentation grant exists
	operate_blocks INTEGER NOT NULL DEFAULT 0,
	eligible INTEGER NOT NULL,                -- grouping and gallery input (§2.4)
	photo_id INTEGER,                         -- NULL when not eligible
	analysis_id INTEGER,                      -- first 8 bytes of SHA-256 over the AssetKey JSON, NULL for Amazon
	analysis_revision INTEGER,                -- first 8 bytes of SHA-256 over revision, NULL for Amazon
	analysis_ready INTEGER NOT NULL DEFAULT 0, -- 1 while the asset is in the analysis projection
	UNIQUE(scope_id, native_id)
);
CREATE INDEX asset_photo ON asset(photo_id) WHERE photo_id IS NOT NULL;
CREATE INDEX asset_stack ON asset(scope_id, stack_id) WHERE stack_id IS NOT NULL;
CREATE INDEX asset_unindexed ON asset(scope_id, pk) WHERE fingerprints_complete = 0;
CREATE INDEX asset_signature ON asset(content_signature) WHERE content_signature IS NOT NULL;
CREATE INDEX asset_geo ON asset(geo_cell) WHERE geo_cell IS NOT NULL;
CREATE INDEX asset_captured ON asset(captured_at DESC) WHERE captured_at IS NOT NULL;
CREATE INDEX asset_analysis ON asset(analysis_id) WHERE analysis_id IS NOT NULL;

CREATE TABLE asset_resource (
	asset_pk INTEGER NOT NULL REFERENCES asset(pk) ON DELETE CASCADE,
	ordinal INTEGER NOT NULL,
	native_id TEXT NOT NULL, name TEXT NOT NULL, role INTEGER NOT NULL,
	sha1 BLOB, bytes INTEGER,
	name_key TEXT,        -- lowercased name, only for Image and RawImage originals with a name and a finite capture instant
	instant_bits INTEGER, -- f64 bits of asset.captured_at, set with name_key
	PRIMARY KEY(asset_pk, ordinal)
) WITHOUT ROWID;
CREATE INDEX resource_sha1 ON asset_resource(sha1, asset_pk) WHERE sha1 IS NOT NULL AND role <> 4;
CREATE INDEX resource_name ON asset_resource(name_key DESC, instant_bits DESC, asset_pk DESC) WHERE name_key IS NOT NULL;

CREATE TABLE photo (
	id INTEGER PRIMARY KEY,                   -- MIN(member asset.pk)
	member_count INTEGER NOT NULL,
	ungated_members INTEGER NOT NULL,         -- members that are not Apple assets
	scope_mask INTEGER NOT NULL,              -- OR of scope.bit of the members
	presence_class INTEGER NOT NULL,          -- group-local half of Presence (§2.3)
	preview_asset INTEGER NOT NULL,
	sort_instant REAL,                        -- preview asset captured_at when finite, else NULL
	local_day INTEGER,                        -- yyyymmdd of sort_instant in kv['timeline.zone']
	sort_name TEXT NOT NULL,                  -- lowercased name of the first member
	flags INTEGER NOT NULL,                   -- 1 favorite, 2 video, 4 live, 8 raw, 16 has deletion blockers, over every member
	ungated_flags INTEGER NOT NULL,           -- the same bits over non-Apple members only (§2.4)
	playback INTEGER NOT NULL                 -- 0 none, 1 video, 2 live (media::kind)
);
CREATE INDEX photo_by_time ON photo(sort_instant DESC, id DESC, local_day, flags, ungated_flags, scope_mask, ungated_members, presence_class)
	WHERE sort_instant IS NOT NULL;
CREATE INDEX photo_undated ON photo(id, flags, ungated_flags, scope_mask, ungated_members, presence_class)
	WHERE sort_instant IS NULL;
CREATE INDEX photo_by_name ON photo(sort_name DESC, id DESC, local_day, flags, ungated_flags, scope_mask, ungated_members, presence_class);

CREATE TABLE photo_text (photo_id INTEGER PRIMARY KEY REFERENCES photo(id) ON DELETE CASCADE,
	text TEXT NOT NULL,                       -- names, resource names and description of every member; dates are searched through local_day
	ungated_text TEXT);                       -- the same over non-Apple members; NULL when it equals text
CREATE TABLE photo_stat (gated INTEGER PRIMARY KEY CHECK(gated IN (0,1)),
	total INTEGER NOT NULL, favorites INTEGER NOT NULL, videos INTEGER NOT NULL, live INTEGER NOT NULL, raw INTEGER NOT NULL);
-- Triggers on photo keep both rows. Row 0 counts every photo from flags.
-- Row 1 counts photos with ungated_members > 0 from ungated_flags.

CREATE TABLE fence (
	provider INTEGER NOT NULL, scope TEXT NOT NULL, native_id TEXT NOT NULL,
	kind INTEGER NOT NULL,                    -- FenceKind (§2.4)
	owner TEXT NOT NULL,                      -- journal row ID or session owner ID
	session INTEGER NOT NULL,                 -- 1: deleted at open
	witness BLOB,                             -- conditional kinds: the operation's witness digest
	satisfied INTEGER NOT NULL DEFAULT 1,     -- conditional kinds: 1 only while the rule in §2.4 holds
	PRIMARY KEY(provider, scope, native_id, kind, owner)
) WITHOUT ROWID;
CREATE INDEX fence_owner ON fence(kind, owner);

CREATE TABLE receipt (
	id TEXT PRIMARY KEY, created_at REAL NOT NULL,
	phase INTEGER NOT NULL, intent INTEGER NOT NULL,
	destination_provider INTEGER NOT NULL, destination_scope TEXT NOT NULL,
	rev INTEGER NOT NULL DEFAULT 1,
	attempt_id BLOB UNIQUE,                   -- set by every stage that authorizes a native call (§3.4)
	body TEXT NOT NULL                        -- TransferReceipt JSON, the saved evidence
) WITHOUT ROWID;
CREATE INDEX receipt_open ON receipt(phase) WHERE phase IN (0, 2, 4);  -- Copying, DeletingSource, DeletionUncertain
CREATE INDEX receipt_recent ON receipt(created_at, id);
CREATE TABLE receipt_member (
	receipt_id TEXT NOT NULL REFERENCES receipt(id) ON DELETE CASCADE,
	side INTEGER NOT NULL,                    -- 0 source, 1 destination
	provider INTEGER NOT NULL, scope TEXT NOT NULL, native_id TEXT NOT NULL,
	checksums BLOB NOT NULL,                  -- sorted 20-byte sha1 values of the member's originals
	PRIMARY KEY(receipt_id, side, provider, scope, native_id)
) WITHOUT ROWID;
CREATE INDEX receipt_member_key ON receipt_member(provider, scope, native_id);

CREATE TABLE journal (
	family INTEGER NOT NULL,                  -- JournalFamily
	id TEXT NOT NULL,
	ordinal INTEGER NOT NULL,                 -- insertion order in the family, the Vec order today
	phase INTEGER NOT NULL,                   -- family-specific phase code
	rev INTEGER NOT NULL DEFAULT 1,
	attempt_id BLOB UNIQUE,                   -- set by every stage that authorizes a native call (§3.4)
	body TEXT NOT NULL,                       -- serde JSON of the family's record type
	PRIMARY KEY(family, id)
) WITHOUT ROWID;
CREATE UNIQUE INDEX journal_order ON journal(family, ordinal);
CREATE INDEX journal_phase ON journal(family, phase);
-- One ID namespace across families, today's `define(&mut ids, ..)` in validate_library (§5.2).
CREATE TABLE journal_name (name TEXT PRIMARY KEY, family INTEGER NOT NULL, id TEXT NOT NULL) WITHOUT ROWID;
-- References between records: supersedes, closures, restores.
CREATE TABLE journal_ref (family INTEGER NOT NULL, id TEXT NOT NULL, kind INTEGER NOT NULL, target TEXT NOT NULL,
	PRIMARY KEY(family, id, kind, target)) WITHOUT ROWID;
CREATE INDEX journal_ref_target ON journal_ref(target, kind);
CREATE UNIQUE INDEX journal_discharge ON journal_ref(target) WHERE kind = 0;  -- one closure or successor per historical step

CREATE TABLE album_scope (scope_id INTEGER PRIMARY KEY REFERENCES scope(id) ON DELETE CASCADE,
	access INTEGER NOT NULL, collections TEXT NOT NULL);       -- StoredCollection list JSON
CREATE TABLE album (
	id INTEGER PRIMARY KEY, scope_id INTEGER NOT NULL REFERENCES scope(id) ON DELETE CASCADE,
	native_id TEXT NOT NULL, ordinal INTEGER NOT NULL, title TEXT NOT NULL,
	body TEXT NOT NULL,                       -- StoredAlbum JSON without members
	UNIQUE(scope_id, native_id)
);
CREATE TABLE album_member (
	album_id INTEGER NOT NULL REFERENCES album(id) ON DELETE CASCADE,
	ordinal INTEGER NOT NULL, native_id TEXT NOT NULL,
	PRIMARY KEY(album_id, ordinal)
) WITHOUT ROWID;
CREATE INDEX album_member_asset ON album_member(native_id, album_id);

CREATE TABLE trash_item (scope_id INTEGER NOT NULL REFERENCES scope(id) ON DELETE CASCADE,
	native_id TEXT NOT NULL, ordinal INTEGER NOT NULL, body TEXT NOT NULL,   -- TrashItem JSON
	PRIMARY KEY(scope_id, native_id)) WITHOUT ROWID;
CREATE UNIQUE INDEX trash_order ON trash_item(scope_id, ordinal);

CREATE TABLE connection (kind INTEGER NOT NULL, id TEXT NOT NULL, ordinal INTEGER NOT NULL, body TEXT NOT NULL,
	PRIMARY KEY(kind, id)) WITHOUT ROWID;
CREATE TABLE kv (key TEXT PRIMARY KEY, rev INTEGER NOT NULL DEFAULT 1, body TEXT NOT NULL) WITHOUT ROWID;

-- Session tables. recover_open empties them.
CREATE TABLE selection (asset_pk INTEGER PRIMARY KEY REFERENCES asset(pk) ON DELETE CASCADE);
CREATE TABLE preview_preference (asset_pk INTEGER PRIMARY KEY REFERENCES asset(pk) ON DELETE CASCADE);
CREATE TABLE presentation_grant (asset_pk INTEGER PRIMARY KEY REFERENCES asset(pk) ON DELETE CASCADE);
CREATE TABLE scan_seen (scope_id INTEGER NOT NULL, asset_pk INTEGER NOT NULL, PRIMARY KEY(scope_id, asset_pk)) WITHOUT ROWID;

-- Analysis tables (models, generations, jobs, shards, index_vectors, embedding_vectors, inference tables) are
-- in schema.sql. jobs holds scope_id, asset and revision as integers, equal to asset.analysis_id and analysis_revision.
```

Apple scans arrive newest first. The indexes on time and name are descending so that such a scan appends to them; ascending ones were left with half-empty pages. SQLite reads an index in both directions, so every query keeps its plan.

Access patterns and the index that serves each:

| Pattern | Served by |
| --- | --- |
| Point lookup by key (`check_content_keys`, `current_assets`, `check_catalog_source`, `protection::current_asset`) | `UNIQUE(scope_id, native_id)` |
| `preserve_original_fingerprints`, O(k·N) today | Key lookup in `asset`, then `receipt_member_key` |
| Unification edges | `resource_sha1`, `receipt_member_key`, `asset_stack`, `resource_name` |
| Browse, sort, count | `photo_by_time`, `photo_undated`, `photo_by_name` (covering), `photo_stat` |
| Fences per key, 15 linear scans today | `fence` primary key prefix `(provider, scope, native_id)` |
| Index candidates | `asset_unindexed`, `scope.incomplete_assets` |
| Move eligibility for one photo | Members through `asset_photo`, flag bit 16, receipts through `receipt_member_key` |
| Organization places, duplicates, recollections | `asset_geo`, `asset_signature`, range seeks on `asset_captured` |
| Receipt recovery at open | `receipt_open` |
| Journal recovery and history pages | `journal_phase`, `journal_order` |
| Journal ID uniqueness and reference checks (§5.2) | `journal_name` primary key, `journal_ref_target`, `journal_discharge` |
| Apple freshness check | `scope.change_token`, one row |

### 2.3 Unified photos: materialized, repaired per transaction

The grouping rule does not change. The pure functions `domain::catalog` (verified `domain.rs:434`) and `display_catalog::photos` (verified `display_catalog.rs:24`) move to `suwop-catalog/src/unify.rs`. They stay the single definition of grouping and also serve as the test oracle. `catalog::materialize` calls them on a small closed set.

Every write that can change grouping reports its touched asset rows. Before commit, the transaction runs this repair once.

1. **Seed.** S is the set of touched assets. K is the set of their edge keys, both the old keys (read before the write) and the new keys (after it). Edge keys are original checksums, receipt IDs, `(scope_id, stack_id)` and `(name_key, instant_bits, is_raw)`. D starts as S, plus every member of each old photo of an asset in S, plus every eligible asset that carries a key in K. A newly inserted asset has no `photo_id`, so its new keys alone pull in every candidate that shares them.
2. **Close.** Repeat until D stops growing. For each edge key of an asset in D, add every eligible asset with the same key through the four edge indexes, plus all members of its current photo. D is then closed under every potential edge, including name keys that are ambiguous today. That matters because the name rule builds per-provider candidate sets (verified `display_catalog.rs:53-58`) and joins only when exactly one Apple root and one Immich root share a key (verified `:79-88`), after a hash-conflict check against the evolving roots (verified `:97-110`). A third candidate must be inside D to break or form a join.
3. **Regroup.** Load D as per-scope `LibrarySnapshot` values plus the receipt edges that touch D. Run `unify::photos`. No potential edge leaves D, so the result equals a full recompute for these assets.
4. **Write.** Delete the old `photo` rows of D. Insert the new rows with their derived columns. Set `asset.photo_id`. Rewrite `photo_text`. Then run `selection::reconcile` on the new photos (below).
5. **Report.** Add the old and new photo IDs to the transaction's `ChangeSet`.

**Selection rule.** A photo counts as selected only when every member is both selected and authorized (verified `gallery_selection.rs:35-39`). Authorized means the key is in the ordinary operation projection (verified `app.rs:1547-1556`). In the target that is `eligible = 1 AND operate_blocks = 0`, and for an Apple member the session gate is open. `selection::reconcile` deletes the selection rows of every touched photo that fails this rule. It runs after every regroup, every eligibility change, and when the Apple gate closes. It never inserts rows. A merge therefore never selects new keys, and a regrant changes authorization without selecting anything. This keeps today's rule that a key retired by a merge cannot come back after a split (verified `gallery_selection.rs:51-52`).

**Closure size.** Memory is bounded by the closure, not by the library. Each repair records |D| in a counter that the perf trace exports. PR 1 records the largest potential-edge closure on the synthetic 100k library and on the owner's real library, with a census tool that reads today's v6 catalog. The limit is 5,000 assets (estimate: about 5 MiB of decoded `StoredAsset`). If the census or the counter exceeds it, the plan adds candidate A's fallback: closure discovery and union-find run over work tables (`dirty_asset`, `dirty_key`, `uf(asset_pk, parent, rank)`) with a bounded queue, replaying the grouping passes in the legacy order, with the pure function as its oracle. Nothing of it is built before a measurement crosses the limit.

**Presence.** `photo.presence_class` stores only the group-local facts. Session facts enter at query time.

```rust
pub enum PresenceClass { Offline, Merged, MultiScope { consistent: bool }, AmazonOnly, AmazonMixed { consistent: bool },
	Pair { consistent: bool }, AppleSolo { complete: bool }, ImmichSolo { complete: bool } }
pub struct ScopeFlags { pub current: u64, pub indexed: u64 }   // bitsets over scope.bit
pub fn presence(class: PresenceClass, scope_mask: u64, flags: &ScopeFlags) -> Presence;
```

A presence filter binds `ScopeFlags` as parameters. A scope becoming indexed changes the presence of 100,000 photos without one row write. A property test in PR 3 checks `presence(class(g), mask(g), flags(s)) == group_presence(g, snapshots(s))` over generated groups and scope states, with `group_presence` (verified `domain.rs:302`) as the oracle.

Incremental cost per kind of change:

| Change | Touched set S | Cost |
| --- | --- | --- |
| Full refresh | Rows whose `scan_hash` differs, new rows, rows swept at scan end | O(changes) writes after O(N) key probes |
| Apple delta | Upserted and absent rows of the delta | O(changes) |
| Mutation (favorite, metadata, edit, fingerprint) | The written assets | O(closure) |
| Receipt phase change | The receipt's member keys | O(closure) |
| Deletion, trash, forget connection | The removed assets, in batches of 512 | O(removed) |
| Fence or grant added or removed | Assets whose `eligible` flips | O(keys) |
| Conditional fence recomputed (§2.4) | Assets whose `satisfied` flips | O(fenced keys) |
| Preview preference | The photo's members, derived columns only | O(members) |
| Scope availability flip | None. Availability is a query-time gate | O(1) |
| Time zone change | No regroup. Batched `UPDATE` of `local_day` and the date terms in `photo_text` | O(N), 5,000 rows per transaction |

### 2.4 Eligibility, fences and the session gate

`asset.eligible` holds durable facts only. The asset is in its scope's inventory. An Apple asset belongs to `kv['apple.scope']`. `hard_blocks = 0`. Either `soft_blocks = 0` or a `presentation_grant` row exists. One `match` in `catalog/fences.rs` maps each `FenceKind` to its effects, taken from `ContentAccess::can_operate` and `can_present` (verified `privacy.rs:139-148`).

| FenceKind | Source today (verified) | Effect |
| --- | --- | --- |
| `AppProtected` | `protected_entries` (`privacy.rs:113-117`) | Hard, operate |
| `LiveHeld` | Live batch resources (`immich_live_writes/holds.rs:56-63`) | Hard, operate |
| `MetadataIntentHold` (session) | Unverified metadata intent | Soft, operate |
| `MetadataInFlight` (session) | Apple metadata intent after exact stage authorization and revision check | Operate only. Ordinary reads still require all other visibility checks |
| `AppleVisibility` | `apple_visibility_operations` `o.fences(k)` (`privacy.rs:103-109`) | Soft, operate |
| `ImmichVisibility` (conditional) | `immich_visibility::fences` (`immich_visibility.rs:388-427`) | Soft and operate unless `satisfied` |
| Duplicate in scan (the `asset.duplicate_in_scan` column, no fence row) | Apple duplicates (`privacy.rs:89-91`, `:103-104`) | Soft, operate |
| `TrashPending`, `UncertainSource`, `DeletingSource` | `trash_fence.rs`, receipts | Operate and write only |

The Immich visibility fence is not a function of its journal record. It reads the session's Immich scope access and compares the asset's current witness with every related operation's witness (verified `immich_visibility.rs:413-426`). Its fence row therefore stores the witness and a `satisfied` bit. `satisfied = 1` holds only while the Immich scope is Full in this session and the asset's witness equals every related operation's witness. Writers recompute it in five places: `put_journal` of a visibility record, `upsert_assets` of the key, `recover_open` (sets 0, since no scope is Full at open), `finish_scan` of that Immich scope with Full access, and a session access loss for that scope (sets 0). Each touches only keys with visibility records, so the cost is bounded by user operations, not by the library. PR 5 checks the whole mapping with an equality test against `ContentAccess::new` over generated libraries while both exist.

**The session gate.** Session availability is never written into rows. Today only Apple content is gated. Apple assets show only while the Apple snapshot is not `Unavailable` (verified `privacy.rs:83-102`), and every launch and every PhotoKit change makes it unavailable until a full rescan. In the target the gate is a query parameter.

```sql
-- :apple_ok is SessionAccess for the Apple scope
WHERE (:apple_ok OR p.ungated_members > 0
       OR EXISTS (SELECT 1 FROM asset a JOIN scan_seen s ON s.asset_pk = a.pk WHERE a.photo_id = p.id))
```

With change tokens (§6.2) the gate changes as follows.

- `apple_ok` starts false at launch. It becomes true when the token check finds no change, when a delta commits, or when a full scan finishes. This replaces "every launch hides Apple until a full rescan".
- A change signal does not close the gate. The delta runs with the gate open, and its first transactions remove deleted and newly hidden assets.
- The gate closes only on an Apple authorization change or a full-scan fallback (no token, limited access, history unavailable, too many changes). A full scan reveals assets batch by batch through `scan_seen`, newest first.
- Both iOS and macOS ship with history enabled. In a full scan starting
  with no Apple assets, the unfiltered timeline may skip per-row witness
  lookups for pagination while all Apple inserts are witnessed scan pages.
  This fact belongs to the pinned SQLite snapshot. Recovery, clearing
  witnesses and other Apple writes discard it. Preview authorization is
  still checked separately.
- A successful Apple-only favorite toggle can retain the presentation
  generation when the complete native readback differs only in the favorite
  bit and no concurrent change intervened. The gallery still receives the
  new sequence and badges. Other edits use ordinary invalidation.
- `Event::AppleChanged` signals a grant or Limited membership change. Builds
  without history support also use this path
  and retire presentations immediately before a full refresh.
  `AppleHistoryChanged` signals uninterrupted Full access with history. Rust coalesces the
  latter through native close and commit, then checks independently of remote
  listing. Previous album grants survive a change signal. Explicit loss of
  authorization still retires both grants and fences outstanding work.
- Nested connection refreshes use the same single Apple cursor. A failed
  observer read may retry once under the same authorization. Pending album
  requests resume after the workflow and asset check finish.
- A notification still awaiting changed identifiers after two seconds retires
  Apple presentations. New signals cannot extend the oldest deadline. This
  safeguard does not establish the time to update the catalog or pass S9.

**Derived fields while the gate is closed.** A photo with Apple and non-Apple members is shown through its non-Apple members only. Row assembly drops members that are not presentable and picks the preview among the rest.

- Only the sort key may reflect a gated Apple member: `sort_instant`, `local_day` and `sort_name`, that is, the tile's position and its date section. A date search follows `local_day` too, also during a scan, so it finds a photo in the section that shows it.
- Everything a user reads or counts comes from presentable members only: preview, playback, badges, title, member count and every detail field; flag filters and their totals (`ungated_flags`); summary counts (`photo_stat` row 1); text search (`photo_text.ungated_text`). A photo whose only members are gated Apple assets is neither shown nor counted.

That rule is OD-B. With token checks the gate is closed only from launch to the first check and during a full-scan fallback.

Grouping by stacks and by name and instant uses the persisted inventory and does not dissolve while a scope is unavailable (OD-A). Ties in date order break by `photo.id` in the sort's direction (OD-C).

### 2.5 What stays JSON, and the analysis projection

JSON stays where a row is an evidence document that one module reads and writes whole and SQL never filters by its inner fields.

- `receipt.body`. `verify_source` and `verify_destination` compare the saved receipt with fresh exports. The keys and checksums that grouping needs are extracted into `receipt_member`.
- `journal.body`. Twelve families with their own nested record types and reducers. Phases, fences, names, references and attempt IDs are extracted. Normalizing each family buys no query.
- `album.body`, `album_scope.collections`, `trash_item.body`, `connection.body`, `kv.body`. Small, read whole.
- `asset.deletion_blockers`. A short list of display strings.

Assets are not JSON. The 316-byte asset JSON stored twice is the largest table today, and every hot query filters on its fields.

The analysis projection keeps no separate copy. The `assets(id, revision, json)` table is dropped. `asset.analysis_ready` is 1 exactly when the asset is in the projection that `analysis::visible_assets` defines. `analysis_id` depends only on the asset key, so an asset that leaves a limited scan and returns meets its old jobs. Analysis SQL joins `asset a ON a.analysis_id = j.asset AND a.analysis_revision = j.revision` and requires `analysis_ready`. The identity and the revision are eight-byte digests because both appear in every job and its index: as text they took about 1,060 of the 2,423 bytes that an analyzed photo used. The outbox statements (`obsolete_changed`, `enqueue_changed`, `reopen_ready_generations`, `detach_confirmed_removed`) move into `suwop-catalog/src/outbox.rs` and run inside the asset's write transaction, so metadata and the outbox still commit together as `docs/local-analysis-store.md` requires.

## 3. Rust architecture

### 3.1 Crates and modules

```
suwop-catalog      (new, bottom) types, schema.sql, every catalog statement, materializer, outbox, fixtures
  src/model.rs  schema.sql  epoch.rs  pool.rs  tx.rs  assets.rs  scan.rs  unify.rs  materialize.rs
  src/fences.rs  journal.rs  receipts.rs  stage.rs  albums.rs  trash.rs  settings.rs  browse.rs
  src/selection.rs  organization.rs  outbox.rs  recover.rs  changes.rs
  src/fixture.rs    (feature "test-support")
suwop-core         domain decisions, workflows, Crux app, read models
  src/query/{mod,gallery,sections,photo,albums,search,selection,transfers,trash,organization,library,changes}.rs
  src/session.rs  src/workflow/*  src/app.rs
suwop-local-store  analysis engine, inference admission and worker
suwop-ffi          C ABI: suwop_open, suwop_call, suwop_query
```

`suwop-catalog` depends on `serde`, `serde_json`, `sha2`, `chrono`, `chrono-tz` and `rusqlite =0.40.1` (bundled). All are in the workspace today, so the crate adds no transitive crate. PR 2 reports `cargo tree -e normal` before and after, as AGENTS.md requires. `suwop-core` must not name `rusqlite`, and `suwop-catalog` exports no `rusqlite` type. A rule in `scripts/repo/check_architecture.py` asserts both. Core therefore cannot write SQL or hold a raw connection. That boundary is why this is a crate and not a module.

`suwop-local-store` keeps its analysis engine and SQL. It opens its own connection to `catalog.sqlite3` after `Catalog::open`, writes only analysis tables, and reads only the analysis columns of `asset`, plus the key and revision of the assets a search found. Its tests prepare every statement against the real `schema.sql`, so a schema change that breaks them fails `make check`. Its catalog half (`catalog.rs`, `catalog_rows.rs`, `catalog_assets.rs`, the `Read`/`Persist` commands in `api.rs`, `migration-v1.sql` to `migration-v6.sql`) is deleted.

### 3.2 Connections and concurrency

```rust
pub struct Catalog { /* writer: Mutex<Connection>, readers: pool of 3, changes: ring of 64 ChangeSets, seq: AtomicU64 */ }

impl Catalog {
	pub fn open(root: &Path) -> Result<Arc<Self>, StoreError>;   // one Arc per root. Epoch check (§8.1), recover_open (§5.3)
	pub fn read<T>(&self, f: impl FnOnce(&ReadTx<'_>) -> Result<T, StoreError>) -> Result<T, StoreError>;
	pub fn write<T>(&self, f: impl FnOnce(&mut WriteTx<'_>) -> Result<T, StoreError>) -> Result<Committed<T>, CommitError>;
	pub fn changes_since(&self, seq: ChangeSeq) -> Changes;
	pub fn seq(&self) -> ChangeSeq;
}
pub struct Committed<T> { pub value: T, pub seq: ChangeSeq }
pub enum CommitError {
	Rejected(StoreError),   // the closure returned Err or a constraint failed. Rolled back for certain
	Unknown(StoreError),    // COMMIT itself failed with an I/O error. The transaction may be durable
}
```

- **One writer.** The writer connection sits behind a `Mutex`. `write` runs `BEGIN IMMEDIATE`, the closure, the materializer repair, the outbox update and `COMMIT`. A closure is synchronous, so no transaction spans an `await` or an external call.
- **Readers.** Three read-only connections in WAL mode. `read` opens a deferred transaction on one of them and gives a consistent snapshot that a concurrent write neither blocks nor changes. UI queries use only `read`. A `read` after a failed commit sees every frame that reached the WAL.
- **Analysis.** The analysis engine's connection is a second writer for analysis tables only, serialized by SQLite with `busy_timeout`, as today.
- **Pragmas.** `journal_mode=WAL`, `synchronous=FULL`, `foreign_keys=ON`, `busy_timeout=5000`, as today. `cache_size` is 8 MiB for the writer and 4 MiB per reader, a 20 MiB cap. `journal_size_limit` is 64 MiB.
- **Tests.** `Catalog::open_temp()` uses a temporary file. `Faults` (test-support) makes the nth commit return `Rejected` or `Unknown`.

### 3.3 The role of Crux (decision: hybrid, storage is a direct port)

Crux keeps what it is good at: events in, external effects out, a serialized reducer, generated Swift types. It stops owning the catalog.

- `Model` loses `state: SavedLibrary`, `browser`, `gallery_selection_keys`, `preview_preferences` and `apple_scan_preview`. It gains `catalog: Arc<Catalog>`, `roster: Roster` and `access: SessionAccess`. `crux_core::App::Model` has no `Default` bound (verified `crux_core-0.20.0/src/lib.rs:261`), and the FFI already builds the core with `Core::new_with`.
- `ShellOperation` loses `ReadState`, `ReadStateVersioned`, `Persist` and `PersistIfCurrent`. Storage is not an effect. Network, PhotoKit, Keychain, prompts and file work stay effects that Swift executes.
- `Event::Progress` and `Event::Finished` lose their `state` field. A workflow commits its own writes.
- `view()` returns `ShellView` and never touches SQLite.
- Pure decision code stays pure: `transfer_lifecycle::reduce`, `verify_source`, `verify_destination`, `unify`, `presence`, the journal reducers. They take loaded rows and return a decision. The workflow is the imperative shell around them.

The domain reads and writes storage through these signatures. `WriteTx` dereferences to `ReadTx`.

```rust
impl ReadTx<'_> {
	pub fn scope(&self, provider: Provider, name: &str) -> Result<Option<ScopeRow>>;
	pub fn asset(&self, key: &AssetKey) -> Result<Option<AssetRow>>;
	pub fn assets(&self, keys: &[AssetKey]) -> Result<Vec<Option<AssetRow>>>;
	pub fn photo(&self, id: PhotoId) -> Result<Option<PhotoRow>>;
	pub fn photo_of(&self, key: &AssetKey) -> Result<Option<PhotoRow>>;
	pub fn fences(&self, keys: &[AssetKey]) -> Result<Vec<FenceHit>>;
	pub fn unindexed(&self, scope: ScopeId, after: Option<AssetPk>, limit: u32) -> Result<Vec<AssetKey>>;
	pub fn receipt(&self, id: &str) -> Result<Option<Versioned<ReceiptRow>>>;
	pub fn receipts_touching(&self, keys: &[AssetKey]) -> Result<Vec<ReceiptRow>>;
	pub fn journal<R: JournalRecord>(&self, id: &str) -> Result<Option<Versioned<R>>>;
	pub fn journal_page<R: JournalRecord>(&self, after: Option<i64>, limit: u32) -> Result<Vec<Versioned<R>>>;
	pub fn journal_in_flight<R: JournalRecord>(&self) -> Result<Vec<Versioned<R>>>;   // journal_phase, in-flight phases only
	pub fn stage_landed(&self, key: &StageKey) -> Result<Option<RowRev>>;             // §3.4: Some only for this exact attempt and phase
	pub fn kv<T: DeserializeOwned>(&self, key: KvKey) -> Result<Option<Versioned<T>>>;
}
impl WriteTx<'_> {
	pub fn upsert_assets(&mut self, scope: ScopeId, assets: &[StoredAsset], mode: Upsert) -> Result<UpsertReport>;
	pub fn remove_assets(&mut self, keys: &[AssetKey]) -> Result<u32>;
	pub fn begin_scan(&mut self, scope: ScopeId) -> Result<ScanId>;
	pub fn scan_batch(&mut self, scan: ScanId, batch: &[StoredAsset], absent: &[String]) -> Result<UpsertReport>;
	pub fn finish_scan(&mut self, scan: ScanId, end: ScanEnd) -> Result<ScanReport>;   // Full sweeps unseen rows. Both store the token
	pub fn set_fences(&mut self, owner: &FenceOwner, kind: FenceKind, keys: &[AssetKey]) -> Result<()>;
	pub fn clear_fences(&mut self, owner: &FenceOwner, kind: FenceKind) -> Result<()>;
	pub fn put_stage(&mut self, write: StageWrite<'_>) -> Result<RowRev>;              // §3.4
	pub fn put_receipt(&mut self, row: &ReceiptRow, expected: Option<RowRev>) -> Result<RowRev>;   // Err(Stale) on a version mismatch
	pub fn put_journal<R: JournalRecord>(&mut self, record: &R, expected: Option<RowRev>) -> Result<RowRev>;
	pub fn delete_journal<R: JournalRecord>(&mut self, id: &str, expected: RowRev) -> Result<()>;
	pub fn put_kv<T: Serialize>(&mut self, key: KvKey, value: &T, expected: Option<RowRev>) -> Result<RowRev>;
}
pub enum Upsert { Scan, Verified, Fingerprints }   // Scan keeps cached sha1 for an unchanged revision and resources
pub enum ScanEnd { Full { access: ScanAccess, scanned_at: f64, token: Option<ChangeToken> },
	Delta { token: ChangeToken } }

/// Implemented in suwop-core by each journal family's record type.
pub trait JournalRecord: Serialize + DeserializeOwned {
	const FAMILY: JournalFamily;
	fn id(&self) -> Cow<'_, str>;
	fn phase(&self) -> i64;
	fn fences(&self) -> Vec<(FenceKind, AssetKey, Option<Witness>)>;   // put_journal replaces this record's fence rows
	fn names(&self) -> Vec<Cow<'_, str>>;                              // IDs this record defines in the shared namespace
	fn refs(&self) -> Vec<(RefKind, Cow<'_, str>)>;                    // records this record references
	fn validate(&self, prior: Option<&Self>, tx: &ReadTx<'_>) -> Result<(), String>;   // §5.2
}
```

Why the hybrid, against the alternatives:

- **Storage requests as Crux effects resolved in Rust.** Every read becomes an enum variant, a serialized request and a resumed future. A read-decide-write transaction must be one effect, so the decision moves out of the workflow into the resolver. The 16 s checkpoint came from pushing state through an effect boundary. UI queries bypass Crux anyway, so storage would have two access paths.
- **A storage trait with a fake.** Every query would have two implementations, and the fake would not run the SQL that carries the correctness risk. Tests run on real SQLite.
- **Drop Crux.** It still gives effect IDs, cancellation semantics and Swift type generation for about 110 `ShellOperation` variants. Replacing it does not reduce memory.

### 3.4 Durable stages bound to one attempt

Every row that can authorize a native or provider call carries a unique `attempt_id`. That covers receipts entering `Copying` or `DeletingSource`, every `JournalChange` stage today (verified `workflow/journal.rs:78-104`: Amazon upload stages, Immich intents, promotions, `ImmichMetadataStarted`, pending removal), and the families that call `persist()` before a provider call today: metadata (`SubmittedUnknown`), Apple and Immich visibility, trash and Apple trash operations, protection, edit paste, external imports and Live batches.

```rust
// crates/suwop-catalog/src/stage.rs
pub struct StageWrite<'a> { pub row: StageRow<'a>, pub expected: Option<RowRev>, pub attempt: AttemptId }
pub struct StageKey { pub table: StageTable, pub id: String, pub phase: i64, pub attempt: AttemptId }

// crates/suwop-core/src/workflow/journal.rs
pub(crate) struct DurableStage { binding: StageBinding, attempt: AttemptId }   // not Clone. Built only in this module

fn persist_stage(&mut self, change: JournalChange, expected: Option<RowRev>) -> Result<(DurableStage, RowRev), String> {
	let binding = change.binding();
	let attempt = AttemptId::random();
	let key = change.stage_key(attempt);
	match self.catalog.write(|tx| change.apply(tx, expected, attempt)) {
		Ok(done) => Ok((DurableStage { binding, attempt }, done.value)),
		Err(CommitError::Rejected(e)) => Err(e.message()),
		Err(CommitError::Unknown(_)) => match self.catalog.read(|tx| tx.stage_landed(&key)) {
			Ok(Some(rev)) => Ok((DurableStage { binding, attempt }, rev)),
			Ok(None) => Err(STAGE_NOT_SAVED.into()),
			Err(_) => { self.gate.set(WriteGate::PersistenceUncertainty); Err(STAGE_UNCERTAIN.into()) }
		},
	}
}
```

The rules:

- A `DurableStage` is minted only after a successful commit, or after `CommitError::Unknown` from a fresh read transaction that finds this exact `attempt_id` in the expected phase. A matching `rev` and phase without the attempt ID does not mint one.
- `DurableStage::authorize` keeps today's exact binding check (verified `workflow/journal.rs:68-75`).
- An unacknowledged save stops the workflow before the native call, as today (verified `workflow.rs:1786-1790`).
- `provider::submit_deletion` keeps the final check that every source and verified destination epoch is current, immediately before submission and with no `await` in between (verified `provider.rs:311-321`).
- A stage is single-use. `DurableStage` is not `Clone`, and `authorize` consumes it. It cannot be rebuilt after a restart: its constructor is private, and `recover_open` moves every authorizing phase to its recovery phase before any workflow runs (§5.3).
- `persist_stage` loses its `await` and its `Undo` enum. A rejected transaction rolls back, so an unsent stage cannot become a phantom fence.

### 3.5 Move, written out in full

The shape and order of today's `complete_move` (verified `workflow.rs:1726-1800`) stay. Every check stays. Storage reads become indexed point reads, and each stage is one committed transaction.

```rust
async fn complete_move(&mut self, id: &str, workspace: &str) -> Result<(), String> {
	let Versioned { rev, value: receipt } = self.catalog.read(|tx| tx.receipt(id))?
		.ok_or("移動記録がありません。")?.decode()?;
	// A saved DeletingSource may already have deleted and is never issued again.
	if let Some(step) = transfer_lifecycle::recover(&receipt) {
		self.persist_stage(JournalChange::Receipt(step.receipt), Some(rev))?;
		return Err(DELETION_RESULT_UNKNOWN.into());
	}
	// Copy, legacy, partial and finished receipts stop here.
	if !receipt.move_blockers().is_empty() {
		return Err(receipt.move_blockers().join(" / "));
	}
	// Another receipt's possibly issued deletion of the same source is never retried through this one.
	let source_keys = source_keys(&receipt);
	let others = self.catalog.read(|tx| tx.receipts_touching(&source_keys))?;   // receipt_member_key
	trash_fence::uncertain_source_fence(&others, &source_keys)?;
	self.ensure_connections(providers(&receipt)).await?;
	// Trash checks on both ends (today workflow.rs:1760-1764).
	self.check_transfer_trash(&receipt.source, Some((receipt.destination_provider, &receipt.destination_scope)))?;
	self.check_transfer_trash(&receipt.destination, None)?;
	// Content and fence checks on both ends (today workflow.rs:1766-1767).
	let destination_keys = destination_keys(&receipt);
	let provider = self.check_keys(&source_keys)?;
	self.check_keys(&destination_keys)?;
	let registry = self.registry();
	let deleter = registry.deletion(provider).ok_or_else(|| registry.missing(provider, Ability::SourceDeletion))?;
	// Fresh verification of both ends (today workflow.rs:1773-1777).
	self.workspace(workspace).await?;
	let mut source = self.export(&source_keys, "source").await?;
	let source = transfer_lifecycle::verify_source_evidence(&receipt, &mut source)?;
	let destination = self.export(&destination_keys, "target").await?;
	let destination = transfer_lifecycle::verify_destination_evidence(&receipt, &destination)?;
	let authority = DeletionAuthority::new(&receipt, source, destination)?;
	let step = transfer_lifecycle::reduce(&receipt, LifecycleEvent::AuthorizeDeletion(authority))?;
	let LifecycleEffect::PersistThenDelete(attempt) = step.effect else { return Err(NO_DELETION_STAGE.into()) };
	// One transaction. It re-runs uncertain_source_fence and the fence reads of both key sets, writes
	// DeletingSource with a new attempt ID and DeletingSource fences on the sources, and fails Stale if the
	// receipt changed since it was read. No acknowledged commit, no deletion.
	let (stage, rev) = self.persist_stage(
		JournalChange::DeletingSource { receipt: step.receipt.clone(), recheck: [source_keys.clone(), destination_keys] },
		Some(rev),
	)?;
	// submit_deletion re-checks every epoch with no await before the native call.
	let (event, error) = deletion_event(deleter.delete(self.read_io(), stage, attempt).await);
	let next = transfer_lifecycle::reduce(&step.receipt, event)?;
	// A failed save keeps DeletingSource. recover_open turns it into DeletionUncertain, never a retry.
	self.persist_stage(JournalChange::Receipt(next.receipt), Some(rev))?;
	error.map_or(Ok(()), Err)
}
```

`check_transfer_trash` and `check_keys` read through `self.catalog.read`. A `Moved` receipt replaces only the receipt row, as today (verified `workflow/journal.rs:172-180`). The next refresh removes the deleted sources.

### 3.6 Session state for queries

Queries must not wait for the reducer. After every `update` and `resolve`, the FFI wrapper stores an `Arc<SessionSnapshot>` in an `RwLock`. A query clones the `Arc`.

```rust
pub struct SessionSnapshot {
	pub access: SessionAccess,           // per scope: Full, Limited, Unavailable in this session. apple_ok included
	pub immich: Option<SessionScope>,    // active scope and server version, for move blockers
	pub roster: Arc<Roster>,
	pub gate: WriteGateFlags, pub busy: bool, pub ready: bool,
	pub generations: Generations,        // ordinary, apple, protection, locked, archive
}
```

## 4. Query FFI

### 4.1 Entry point, encoding, threading

```c
uint64_t suwop_open(const char *root);   // opens the Catalog (epoch check, recover_open), then the core
uint8_t *suwop_query(uint64_t handle, uint32_t query, const uint8_t *input, size_t len, size_t *out_len);
void     suwop_query_free(uint8_t *ptr, size_t len);
```

- **Encoding.** JSON in and out, as UTF-8 bytes with an explicit length, in the existing `{"value": …}` or `{"error": …}` envelope. DTOs derive `schemars::JsonSchema`, and Swift types come from `make generate-types`. A binary codec would add a dependency to save about 1 ms per page (estimate). `input_limits.rs` gains a limit per query and an output cap of 256 KiB. A response over the cap is a bug and fails the call.
- **Threading.** `suwop_query` never takes the per-handle runtime mutex. It looks up the reader under a short registry lock. A per-catalog read/write lock pairs the session snapshot with the SQLite snapshot. Updates and effect replies hold the write side through session publication, releasing it before native I/O. Gallery layout, section and page reads can use a WAL snapshot while a batch is being prepared if its sequence exactly matches the published grants. On a mismatch they release the SQLite lease before waiting for publication. Queries using the read lock release it as soon as the SQLite snapshot is pinned. The bounded window delta holds it through the change lookup and tile patch. Swift calls it from `LibraryQuery`, a `Sendable` class with a concurrent `DispatchQueue` (user-initiated) and at most three calls in flight, never on the main actor. The Swift name avoids the bare identifier `Catalog`, which the architecture lint reserves for Rust (verified `scripts/repo/check_architecture.py:8`).
- **Core calls.** `suwop_call` is unchanged for events and effect resolution. Its envelope gains `"catalogSeq": n`. Workflow transactions run inside `update` and `resolve` on the `RustRuntime` actor, which moves to a `DispatchSerialQueue` executor so an fsync never blocks the cooperative pool.
- **Grid geometry in SwiftUI.** iOS 27 makes two iOS 18 APIs available without an availability branch. `onScrollTargetVisibilityChange(idType:threshold:_:)` reports the visible tile positions, which drive page fetches and eviction. `onScrollGeometryChange(for:of:action:)` reports the content offset, which drives the next `DateSections` page and the scrubber. Both are verified in the Xcode 27.2 iPhoneOS SDK (`SwiftUI.swiftmodule/arm64e-apple-ios.swiftinterface:6349-6350` and `:17699-17700`, both `@available(iOS 18.0, macOS 15.0, …)`). They replace per-tile `onAppear` bookkeeping.

### 4.2 Shared request and response types

```rust
pub struct WindowSpec {
	pub source: WindowSource,                  // Gallery | Album { key: AlbumKey } | AlbumCandidates { key: AlbumKey }
	pub query: String, pub filter: PhotoFilter, pub sort: PhotoSort,
	pub presence: Option<Presence>, pub original_match: Option<OriginalMatchFilter>,
	pub provider: Option<Provider>, pub destination: Option<GalleryDestinationKey>,
}
pub enum Grouping { All, Days, Months, Years }
pub struct Cursor { pub instant: Option<f64>, pub name: Option<String>, pub id: PhotoId }   // keyset position in the spec's order
pub struct SectionKey(pub Option<i32>);        // yyyymmdd, yyyymm or yyyy. None is the undated section
pub struct Section { pub key: SectionKey, pub count: u32, pub start: Cursor, pub anchors: Vec<Cursor> }  // one anchor per 4,096 rows
pub struct WindowLayout { pub seq: ChangeSeq, pub total: u32, pub counts: LibraryCounts, pub sections: u32 }
pub struct SectionPage { pub seq: ChangeSeq, pub sections: Vec<Section>, pub next: Option<SectionKey> }
pub struct PhotoTile {
	pub id: PhotoId, pub cursor: Cursor,
	pub preview: Option<PreviewRef>,           // key, cache_id, revision: what a thumbnail request needs
	pub playback: Option<PlaybackKind>, pub badges: u8, pub presence: Presence, pub selected: bool, pub member_count: u8,
}
```

`WindowLayout` has constant size. Section headers come in pages, so no response grows with the library's date span.

### 4.3 Read patterns

| UI pattern (current reader) | Query, request, response | Order and paging | Bound |
| --- | --- | --- | --- |
| Gallery totals and counts (`BrowserView` counts) | `GalleryLayout { spec, grouping } -> WindowLayout` | One covering-index pass counting rows and sections | O(filtered N) time, streamed. Constant response |
| Date sections (`timelineSections`) | `DateSections { spec, grouping, after: Option<SectionKey>, limit <= 256 } -> SectionPage` | Keyset by section key. Rust buckets by `local_day` (OD-D). Swift formats headings | O(log N + rows in the returned sections). At most 256 sections per response |
| Gallery grid (`PhotoGrid.swift`) | `GalleryPage { spec, grouping, section, anchor: Cursor, skip: u32, limit <= 512 } -> { seq, tiles }` | Seek to `anchor`, skip at most 4,095 rows inside the section, read `limit`. Stable for one `seq` | O(log N + 4,096 + limit) |
| Rows after a field change | `PhotoTiles { ids <= 512 } -> { seq, tiles }` | By ID | O(ids) |
| Photo viewer paging (`viewerPages`) | `ViewerPage { spec, cursor, before <= 8, after <= 8 } -> { seq, items }` | Keyset on both sides of `cursor`. Correct after the current photo is deleted, because the cursor still marks its place | O(log N + 16) |
| Return from viewer to grid | `PositionOf { spec, grouping, cursor } -> { section, index }` | Count from the nearest anchor | O(log N + 4,096) |
| Detail, metadata, preview-source menu, editing, media (`preview_choices`, `editing_targets`, `metadata_targets`, `move_sources`, `media`; verified `app.rs:1889-1893`) | `PhotoDetail { id } -> { members, presence, preview_choices, editing_targets, metadata_targets, move_sources, media, description, albums }` | One photo | O(members) |
| Transfer destinations (`transfer_targets`, a library-wide list, verified `app.rs:1430`) | `TransferTargets {} -> Vec<TransferTarget>` | Destination order | Number of destinations |
| Transfer sheet (`TransferViews.swift`) | `Receipts { after: Option<(f64, String)>, limit <= 100 } -> Vec<ReceiptSummary>` with phase, intent, counts, up to three names and `move_blockers`. Blockers are keyed by receipt ID (verified `app.rs:2099`) and computed with `SessionSnapshot.immich`. `ReceiptDetail { id }` | Keyset, newest first, on `receipt_recent` | One page |
| Uploads and intents | `JournalPage { family, after, limit <= 100 }` | Keyset by ordinal, newest first | One page |
| Albums list | `Albums { after: Option<(ScopeId, i64)>, limit <= 200 } -> Vec<AlbumSummary>` with title, permissions, visible count, cover `PreviewRef` | Keyset by `(scope_id, ordinal)` | One page |
| Album members | `GalleryLayout` and `GalleryPage` with `source: Album`. Member order. A photo with several members appears once at its first position (verified `albums.rs:207-216`) | Keyset by ordinal. One section | O(page) |
| Album picker (`AlbumPhotoPicker`) | `GalleryLayout` and `GalleryPage` with `source: AlbumCandidates`. One row per candidate asset: an eligible asset of the album's scope whose exact key is not a member, offered only when the album allows adding and its scope scan is Full (verified `albums.rs:223-232`). A photo whose other copy is already a member still offers this copy | Gallery order, then member order | As gallery |
| Text search | `spec.query` in any window. A word for a kind of photo ("RAW", "動画") matches that kind only, never a name. Other tokens match `instr(coalesce(ungated_text, text), token) > 0` when the gate is closed, `instr(text, token) > 0` otherwise | As gallery | O(N) scan, streamed (A5) |
| Semantic search (`SemanticSearchModel`) | `SemanticHits { model_key, vector, limit 1..=100 } -> Vec<{ asset: AssetKey, distance, tile: PhotoTile }>`. One row per asset hit, as today: the engine caps raw hits at 100 (verified `crates/suwop-local-store/src/engine.rs:239`), Swift asks for 20 (verified `Sources/SuwopShell/LocalStore.swift:123`), and the view renders per hit (verified `App/SemanticSearchView.swift:74`). A hit whose photo is not presentable is dropped. Grouping by photo is OD-G | Distance order | Existing O(N · dims) vector scan. Response has at most `limit` rows |
| Selection (`gallerySelection`) | `SelectionSummary {} -> { photos, assets, actions }`. `PhotoTile.selected` marks rows. Events `Select { ids }`, `SelectRange { spec, seq, from, to }`, `SelectAll { spec, seq }`, `ClearSelection` | Not paged | O(selection) per change, in SQL |
| Stale select-all | `SelectAll` and `SelectRange` return `Stale` and change nothing when a change set after `seq` touches the window's topics. A delayed select-all is never reinterpreted over a newer catalog (verified `gallery_selection.rs:64-65`) | n/a | O(1) check |
| Selection-wide actions | Events take `target: Selection` or `Keys(Vec<AssetKey>)`. Rust resolves the selection at admission | Not paged | O(selection) |
| Organization (`OrganizationView`) | `OrganizationPlaces { limit <= 100 }`, `OrganizationDuplicates { after, limit <= 100 }`, `OrganizationRecollections { reference }`, `OrganizationRecords { group, after, limit <= 100 }` | Places by `geo_cell`, duplicates by `content_signature`, recollections by one range seek on `asset_captured` per earlier year | 100 groups of 100 records, as today |
| Trash and Apple trash | `TrashSummary {}`, `TrashPage { scope, after, limit <= 200 }` | Keyset by ordinal | One page |
| Histories (metadata, visibility, imports, Live placement) | `JournalPage { family, after, limit <= 100 }`, decoded by the owning module | Keyset by ordinal, newest first | One page |
| Settings, connections, destinations | `ShellView` through `suwop_call`. `LibrarySummary {} -> { destinations, pending_apple_count, per-scope counts }` | Not paged | Number of scopes |
| One asset record (`knownAssets` readers today) | `AssetRecord { key } -> Option<StoredAsset>` | By key | One row |
| Progress | Action 17, unchanged, plus `catalogSeq` | Not paged | Constant |
| Thumbnail authority (action 16, `Ordinary(keys)`) | Unchanged request, answered by key lookups on `eligible`, `operate_blocks` and the gate | Not paged | O(keys) |
| Embedding jobs | `Pending`, `Submit`, `Status` through action 15, unchanged | `limit <= 32` | One batch |

Why positions for the grid and keysets for the viewer. A lazy grid must know each section's row count to lay out placeholders and jump to any offset, so it addresses tiles by position. A plain `OFFSET` costs time proportional to the offset. A section page already visits its rows, so it emits one anchor per 4,096 rows for free, and a page fetch never skips more than 4,095 index entries. Unloaded sections are laid out from `WindowLayout.total` minus the loaded rows and corrected when their page arrives. The viewer only moves to neighbors, so it uses a keyset and tolerates inserts and deletes.

### 4.4 Invalidation without a full-view push

```rust
pub struct ChangeSet { pub seq: ChangeSeq, pub topics: Topics, pub photos: SmallSet<PhotoId>, pub albums: SmallSet<AlbumPk> }
// Topics bits: PHOTO_SET, PHOTO_FIELDS, ALBUMS, RECEIPTS, TRASH, JOURNAL(family), SELECTION, SCOPES, ROSTER, THUMBNAILS, GATE
// SmallSet holds up to 256 IDs, then sets `overflow`.
```

1. Every committed write appends its `ChangeSet` to a ring of 64. All catalog writes happen inside `suwop_call`, because workflows are Crux commands polled by `update` and `resolve`. The `catalogSeq` in each envelope is therefore a complete signal. There is no callback and no polling timer. The analysis engine changes only search results and status, which the analysis UI already polls.
2. When `catalogSeq` advances, Swift `WindowRegistry` waits 80 ms to coalesce, then asks once per open window:

```rust
WindowDelta { spec: WindowSpec, grouping: Grouping, since: ChangeSeq, visible: Vec<PhotoId> /* <= 512 */ }
enum WindowDeltaReply { Unchanged { seq }, Rows { seq, tiles: Vec<PhotoTile>, removed: Vec<PhotoId> }, Layout { seq } }
```

3. Rust decides, because only Rust knows whether a change touches the spec's filter or sort keys. `Unchanged` means no change set since `since` intersects the window's topics. `Rows` means only fields changed that the spec neither filters nor sorts on, and no set overflowed, so Swift patches visible tiles. `Layout` means membership or order may have changed, or `since` left the ring. Swift then refetches `GalleryLayout`, the visible `DateSections` pages and the visible tile pages. Old tiles stay on screen until the new layout arrives.
4. A page whose `seq` differs from its layout's `seq` is dropped and triggers a layout refetch. Other windows work the same way with their own topics: the detail panel on its photo ID, `Receipts` on `RECEIPTS`, `SelectionSummary` on `SELECTION`.

`PresentationInvalidations` (FFI action 26) is replaced by topics. `THUMBNAILS`, `GATE` and a generation change in `SessionSnapshot` drive the thumbnail and redaction invalidation that `applyInvalidations` performs today.

## 5. Write path and safety

### 5.1 Transaction boundaries

One stage, one transaction, committed before the external call that the stage authorizes. Nothing is written "at the end" of a workflow. Each family keeps its existing durable phases.

| Workflow | Transactions, in order |
| --- | --- |
| Favorite | T1 admit (fence reads). No durable intent, as today (verified `workflow/favorites.rs:67-81`). Provider write. T2 `upsert_assets(Verified)` for the fresh records, or on error mark the scope unavailable in `SessionAccess` (no row write) |
| Metadata write | T1 admit. T2 the `SubmittedUnknown` record with its attempt ID and intent fences, committed before any provider mutation (verified `workflow/metadata_extended.rs:71-83`). Provider mutation. T3 outcome and fresh assets |
| Copy | T1 admit and the `Copying` receipt with its attempt ID. Import. Readback export. T2 `Copied` receipt, source fingerprints, published destination assets |
| Move completion | §3.5. Recover and load, checks, `DeletingSource` with rechecks and attempt ID, native delete, final phase |
| Amazon upload | Each existing stage is one transaction with an attempt ID before its call: `AmazonUpload` (Submitting), POST, `AmazonCreated`, `AmazonVerified` or `AmazonRelease` |
| Immich upload | `ImmichIntent`, POST, `ImmichIntentPromoted` or `ImmichIntentRemoved`, `ImmichMetadataStarted` before the PUT, `ImmichPendingRemoved` |
| Automatic Apple index | Commit up to 16 assets with `upsert_assets(Fingerprints)` and the cursor in one transaction. Cancellation repeats at most one page |
| Manual index | Store each verified result. Publish progress every 20 assets |
| Full refresh (Immich, Amazon, Apple fallback) | `begin_scan`. One transaction per batch of 512. `finish_scan` sweeps unseen rows and sets `scope.access` (and, for Apple, the token read when the scan opened) |
| Apple delta | One transaction per batch of 256. The last one stores `scope.change_token` and sets `apple_ok` (§6.2) |
| Trash, Apple trash, Apple and Immich visibility, protection, edit paste, Live placement, external import | T1 the journal stage row with its attempt ID and fences, before the native call. T2 the result and the catalog rows together |

### Automatic Apple original matching

The visible app schedules one low-priority worker per library after foreground work settles. The Rust core admits a page only for a full Apple grant with an idle scan and an open write gate. The page omits blocked, hidden, ambiguous and already complete assets. Native I/O streams one PhotoKit resource at a time to a Rust checksum handle and yields between assets. It stops starting new assets after three seconds on a page. Neither automatic nor manual Apple indexing exports an original to disk. Network reads require explicit opt-in for automatic work.

Local pages run first, even with cloud consent and under storage pressure. After four local pages, or once the local pass is exhausted, offer one turn to the cloud worker if capacity allows. An automatic cloud page contains one asset, including every original in its manifest. An iCloud download can itself trigger a PhotoKit change and invalidate the page. Committing before the next download protects the completed prefix. After history reconciliation the worker retries after one second. Cloud pages wait two seconds between reads, independent of network latency.

Before a cloud page and every five seconds during it, check the app volume. Suspend downloads when free space is unknown or at most 10 GiB on macOS or 2 GiB on iOS, or when reported opportunistic capacity is at most 512 MiB. Recheck pressure after one minute. PhotoKit controls retention. Checking the app volume cannot reserve space or measure a library on another volume.

Budget one GiB per batch using the sum of PhotoKit dataSize for all originals in the asset. Reserve another GiB when any size is unknown. Large and unknown manifests run alone with sufficient headroom. Debit estimates before the request, including cancelled reads, and carry the allowance across observer restarts within this app session. At a batch boundary wait at least one minute and require a full GiB above the reserve. This is an admission estimate. Actual downloads and retained bytes may be larger. Size never proves identity.

`apple.index.v1` in `kv` keeps the existing sweep at the root, including its network flag. The optional `other` field holds the independent opposite sweep. Each has its own bounds, last visited key, up to 128 edited row IDs, retry time and aggregate counts. New captures above each initial upper bound have a separate cursor. Overflow edits remain eligible in the next sweep. A size deferral advances only the cloud sweep so smaller assets can proceed. Retry after five minutes at the end of a sweep with size deferrals, otherwise after a day. A batch pause or low space leaves the current item pending. No asset names or original data are stored in this checkpoint.

A catalog sequence change, revocation or cancellation discards the outstanding page. The writer fills fingerprints only for a complete, unchanged original manifest. Cloud-only items advance the cursor while remaining unverified. The checkpoint commits with the catalog repair, so restarting uses the last durable page. A checksum match changes grouping and presence only. Move still requires independent source and destination verification.

#### Optional macOS fingerprint hints

Selecting a Photos library in the personal Mac build temporarily replaces automatic indexing with a separate read-only comparison against the active Immich scope. The sandbox keeps its existing read-only user-selected entitlement. Only an authorized, visible PhotoKit asset at the expected revision can supply a resource fingerprint. Read the selected library's SQLite database without writes. Use the specific original resource, never the primary stable hash as a substitute for a companion. This private schema and CloudPhotoLibrary selector are version-dependent.

Rust considers pending Apple keys in bounded pages and rejects ambiguous names in either scope. A pair needs two distinct Immich assets in the same complete two-member stack. Skip incomplete manifests, including Live Photo. The shell checks ordinary access before and after a bounded download, uses one leased temporary workspace per file, and rechecks the Apple observation. Rust compares length, the downloaded file's Immich checksum and both resource fingerprints. A generation or sequence change drops the result.

Store a digest of the matched manifest in a per-scope, per-Apple-key entry under `apple.hint.v1.` and the sweep position under `apple.hints.v1.` in one transaction. The viewer rebuilds the current scoped manifest before reporting a hint. The hints never feed asset checksums, identity, presence, copy suppression or deletion. Closing the app drops the selected URL. Selecting it again resumes the last committed sweep or starts a new pass after completion.

### 5.2 Journal validators inside the write transaction

Today the Live journal validates a whole-library transition (verified `immich_live_writes/transitions.rs:7-69`). It runs `validate_library` on both states (verified `immich_live_writes/validate.rs:11-43`), which checks connections, per-record validity in five families and one ID namespace across them. It checks the external-import and metadata family transitions (`transitions.rs:14-18`), Live batch, closure and reconciliation growth, and a cross-record rule that one transaction changes at most one outcome and adds nothing else (`transitions.rs:28-64`). It also checks supersede and closure references (verified `immich_live_writes/references.rs:45`, `:61`).

In the target every check still runs on every journal write, inside the write transaction, before commit.

| Check today | Target form | Rows it reads |
| --- | --- | --- |
| One ID namespace across external imports, metadata, Apple and Immich visibility, Live batches and steps (`validate.rs:14-41`) | `journal_name` primary key. `put_journal` inserts `JournalRecord::names()` | One index probe per name |
| Per-record validity (import `validate`, metadata `validate_records`, visibility `validate_operation`, Live batch structure and outcomes) | `JournalRecord::validate` on the record being written | The written record |
| Family transitions (`external_import::validate_transition`, `metadata::validate_record_transition`) | `JournalRecord::validate(prior, …)` on the stored and the new version | The written records and their prior versions |
| References resolve, one closure or successor per historical step, `original_continuation_open` | `journal_ref` rows, the `journal_discharge` unique index, lookups by key | Referenced rows, by key |
| At most one Live outcome change per transaction, and no new batch, closure or reconciliation beside it | A per-transaction check over this transaction's Live writes | This transaction's writes |
| A check over a family's in-flight records | `journal_in_flight` on that family | In-flight rows of that family |
| `connections::validate` | Runs when a connection row is written | Connection rows |

History enters only through unique indexes. Loaded rows are bounded by the records written, the rows they reference and the operations in flight. PR 5 lists each check of `validate_library` and `validate_transition` with its target form and a test that a violating write is `Rejected`. A check that needs more rows than this table allows is named in PR 5 with its bound before it lands.

### 5.3 Recovery at open, idempotency

`Catalog::open` runs one transaction, `recover_open`, before any query or event. It derives every step from the rows that exist.

- Delete all rows of `scan_seen`, `selection`, `preview_preference`, `presentation_grant`, and every `fence` row with `session = 1`.
- Set `satisfied = 0` on every conditional fence (§2.4) and update the affected assets.
- For each receipt in `DeletingSource` (index `receipt_open`), store `transfer_lifecycle::recover(receipt)`, which yields `DeletionUncertain` (verified `transfer_lifecycle.rs:148`, applied at `workflow.rs:295` today). It is never reissued.
- For each journal family, the owning module's `recover` runs over its in-flight phases (`journal_phase`) and moves every authorizing stage to its recovery phase. `recover_imports` is the existing example.

The cost is O(in-flight rows plus conditional fences). Startup writes no scope or asset availability, because session availability lives in `SessionAccess`.

Repeatable by construction:

- `upsert_assets` compares before it writes. The same scan or delta batch twice writes nothing the second time.
- `put_receipt`, `put_journal` and `put_stage` with a stale `expected` return `Stale`.
- The materializer is a pure function of the asset rows, so repairing twice is a no-op.
- The Apple token is stored only by the last delta transaction. A crash before it leaves the old token, and the next check re-applies the delta, which converges.

### 5.4 What replaces `PersistIfCurrent` and whole-library readback

- **`PersistIfCurrent` and `ReadStateVersioned`.** The library-wide revision becomes a per-row `rev`. A workflow that spans an `await` keeps the `RowRev` it read and passes it as `expected`. The Live journal's full read, three-family compare and three retries go away (verified `immich_live_writes/runtime/durable.rs:17-21`, `:53-103`). Its validator runs inside the transaction (§5.2).
- **Whole-library readback compares** (verified `protection.rs:547-566`, `workflow/immich_visibility.rs:97-111`). They exist because a `Persist` effect could fail ambiguously on its way through Swift. A commit is now a synchronous call. `Rejected` means rolled back. Only `Unknown` is ambiguous, and it is settled by the attempt ID (§3.4). A failed settle sets the existing `PersistenceUncertainty` gate, which blocks later writes as today.
- **`Event::Progress` state swaps.** Gone. A reader sees a committed batch through its next read transaction.

## 6. iOS API boundary

### 6.1 Splits

Swift keeps the code that must call an Apple framework. Each adapter holds bounded state.

| API | Swift does | Rust does |
| --- | --- | --- |
| PhotoKit full scan | Holds one lazy `PHFetchResult` and a cursor for the length of one scan. Serves batches | Decides when to scan. Pulls batches, applies `describe_apple`, upserts, sweeps |
| PhotoKit change tokens | Reads `currentChangeToken`, runs `fetchPersistentChanges(since:)`, fetches the changed identifiers, reports authorization | Stores the token, decides delta or full scan, applies the delta |
| PhotoKit change signal | Registers the iOS 27 persistent-changes observer and forwards a signal | Starts a token check |
| Thumbnails and images | `PHImageManager`, `PHCachingImageManager`, `NSCache`. Precaches 32-tile blocks near visible rows within retained pages (OD-H) | Supplies `PreviewRef` in each tile. Answers the authority selector |
| Keychain | Executes `ReadCredential`, `SaveCredential`, `RemoveCredential` | Chooses account names, owns the roster |
| LocalAuthentication | Executes `AuthenticateProtected` | Owns grants, expiry and generations |
| File protection | Sets the class on the catalog directory before `suwop_open` (`LocalStore.prepareDirectories`) (OD-E) | Creates the database and its sidecars inside it |
| URLSession | Sends requests Rust built | Unchanged (owner rule 3) |
| Core ML embedding | Runs the model | Owns jobs and vectors |

### 6.2 Apple freshness: persistent change tokens (owner rule)

The approach follows the Immich iOS app as the coordinator read it (`mobile/ios/Runner/Sync/MessagesImpl.swift`). Immich stores `currentChangeToken` after a successful sync, returns no changes when the stored token equals the current one, otherwise collects inserted, updated and deleted identifiers from `fetchPersistentChanges(since:)` and fetches only those, and falls back to a full sync without a token, under limited access, or when the history fetch throws.

APIs, verified in the Xcode 27.2 SDK headers (`Photos.framework/Headers`):

- `currentChangeToken` and `fetchPersistentChangesSinceToken:error:` (`PHPhotoLibrary.h:166-168`).
- `PHPersistentChange.changeToken` and `changeDetailsForObjectType:error:` (`PHPersistentChange.h`), with `insertedLocalIdentifiers`, `updatedLocalIdentifiers` and `deletedLocalIdentifiers` (`PHPersistentObjectChangeDetails.h`).
- `PHPersistentChangeToken` conforms to `NSSecureCoding` (`PHPersistentChangeToken.h`), so it archives into `ChangeToken` bytes.
- New in iOS 27 and macOS 27: `PHPhotoLibraryPersistentChangesObserver` with `photoLibraryPersistentChangesDidUpdate:`, registered through `registerPersistentChangesObserver:` (`PHPhotoLibrary.h:53-55`, `:152-164`, `API_AVAILABLE(macos(27), ios(27), …)`). The header says the callback fires "when changes are committed to the photo library" on an arbitrary serial queue, needs read-write authorization, and expects the caller to use `fetchPersistentChangesSinceToken:error:` for details. The macOS 27 SDK declares the same.

**Check points (decision).** Rust polls the token at three points.

1. Launch, before the first gallery query returns Apple rows.
2. Return to the foreground (`scenePhase` becomes `.active`, and app activation on macOS).
3. In the foreground, each `photoLibraryPersistentChangesDidUpdate:` callback.

The persistent-changes observer replaces both today's `PHPhotoLibraryChangeObserver` with its retained fetch result of every asset and any timer. Its callback signals exactly the event the token describes, costs nothing while idle, and needs no fetch result. The token comparison makes a redundant signal O(1). The PR 1 device spike confirms that the callback fires for insert, edit, favorite, hide, unhide and delete, and records whether it fires under limited access. If it misses a kind of change, the foreground trigger becomes a 60 s poll of `currentChangeToken` (O(1) per tick). If it does not fire under limited access, a bare `PHPhotoLibraryChangeObserver` registered without any fetch result triggers the full scan that limited access requires anyway.

Authorization status is compared at every check point. A change closes the Apple gate and runs a full scan, as the observer does today (verified `App/PhotoObserver.swift:118-122`). Background refresh through `BGTaskScheduler` is a follow-up. The app already registers an analysis task (verified `App/BackgroundAnalysis.swift:15`). The done predicate does not need it.

**Protocol. Rust decides, Swift reports facts.**

```rust
ShellOperation::AppleChanges { scope: String, since: Option<ChangeToken>, max_changes: u32 /* 10_000, estimate */ }
// -> AppleChangesReply::Unchanged
//  | Delta { scan: String, changes: u32 }
//  | FullRequired { reason: NoToken | Limited | HistoryUnavailable | TooManyChanges | Authorization }
ShellOperation::AppleScanOpen { scope: String, permission: bool }
// -> { scan: String, total: u32, access: ScanAccess, token: ChangeToken }   // currentChangeToken read before enumeration
ShellOperation::AppleScanNext { scan: String, limit: u32 /* 256 */ }
// -> { assets: Vec<AppleFacts>, absent: Vec<String>, done: bool, token: Option<ChangeToken> }   // Delta: token on the last batch
ShellOperation::AppleScanClose { scan: String }                              // completes after cancellation
```

Swift answers `AppleChanges` with facts. `Unchanged` when `since` equals `currentChangeToken`. `FullRequired(NoToken)` without `since`. `FullRequired(Limited)` unless authorization is `.authorized`. `FullRequired(HistoryUnavailable)` when `fetchPersistentChanges(since:)` throws. `FullRequired(TooManyChanges)` when the identifier count passes `max_changes`. Otherwise it keeps the identifier sets and the last change's token and returns `Delta`. Rust owns every threshold and passes it in the request.

Each delta batch carries both kinds of facts.

- Deleted identifiers go into `absent`, in the first batches, so denials land before inserts.
- Inserted and updated identifiers are fetched with the scan's options. The scan excludes hidden assets (verified `App/ApplePhotos.swift:84`). An updated identifier that this fetch does not return is hidden or deleted, and goes into `absent`. That closes the gap in Immich's approach, where an asset hidden since the token is neither updated nor deleted after its non-hidden fetch. Removal from the inventory is what today's full scan does to a hidden asset when it sweeps it.
- Returned assets go into `assets`.

Rust applies `absent` with `remove_assets` and `assets` with `scan_batch` in one transaction per batch. The last transaction stores the token of the last applied `PHPersistentChange` in `scope.change_token` and sets `apple_ok`. A crash before it leaves the old token, and the next check re-applies the delta.

A full scan runs without a token (first launch, epoch reset), under limited access, after a history error, past `max_changes`, and after an authorization change. It closes the gate, reveals batches through `scan_seen`, sweeps unseen rows in `finish_scan`, and stores the token Swift read before enumerating. A change during the scan is therefore re-applied by the next delta.

Native reads keep their own guard. A PhotoKit read refuses a hidden asset (verified `App/ApplePhotos.swift:316`), so a thumbnail request that races a hide still fails closed.

`ApplePhotosStore.knownAssets` is deleted. Its readers call `AssetRecord`. `AppleScanPreview` is deleted.

### 6.3 Immich and Amazon listings

Today the Immich refresh accumulates the scope's records and clones a partial library every 512 records to publish progress (verified `workflow.rs:1005-1012`), then replaces the whole snapshot (verified `workflow.rs:1218-1222`). In the target each listing page goes into `scan_batch` as it arrives. Hydration stays at the current concurrency within a page. Parent and companion lookups read the catalog by key instead of an in-memory map. Amazon keeps its offset paging and total checks. URLSession still executes Rust-built requests.

## 7. Cost budget

All target numbers are estimates for 100,000 assets on an iPhone 14 Pro with iOS 27.2.1. PR 1 turns them into measured baselines and gates. "Today" numbers come from the grounding (M1 Max, CPU time).

| Operation | O(1) or O(page) | O(changes) | Still O(N), streamed | Target at 100k (estimate) | Today |
| --- | --- | --- | --- | --- | --- |
| Startup to first tiles | Open pool, `recover_open`, roster, token check, first page | In-flight rows, conditional fences | `GalleryLayout` count over a covering index (about 4 MiB) | 300 ms, under 30 MiB of catalog memory | 21.1 s CPU, about 1 GiB peak |
| Apple check, no change | Token compare | None | None | 5 ms | Full rescan at every launch |
| Apple delta of k changes | None | k identifier fetches, k upserts or removals in batches of 256 | None | k = 100: 300 ms | Full rescan per change |
| Scroll the grid | `GalleryPage`: seek, at most 4,095 skips, 256 row assemblies, about 50 KiB of JSON | None | None | p95 8 ms in Rust, 16 ms end to end, off the main actor | Rows in memory |
| Open a photo | `PhotoDetail`, `ViewerPage` | None | None | 3 ms | In memory |
| One favorite toggle | Admit, one upsert, one closure, one commit | One `ChangeSet`, one `WindowDelta::Rows` | None | 15 ms including one fsync, under 2 KiB across the FFI | About 16 s CPU per persist |
| Index checkpoint | None | Up to 16 assets and their closures, one commit | None | 20 ms | 16.2 s CPU each, 5,001 times |
| Full provider refresh | None | Writes only for changed, new and removed rows | Listing. Per record: decode, `scan_hash`, one key probe, one `scan_seen` insert | 2 s of Rust CPU plus provider time. Peak memory one batch | Whole snapshot in memory, cloned per 512 records |
| Move of k assets | Receipt reads and writes by ID | Four commits, closures of k assets | None | k = 1: 60 ms of storage time, excluding export and network | Four whole-library persists |
| Text search | None | None | `instr` over `photo_text`, about 8 MiB | 150 ms p95, debounced | Full scan per publish |
| Time zone change | None | None | Batched `UPDATE` of `local_day` | 2 s, rare | Recomputed per publish |
| Native PhotoKit memory | None in steady state | None | One lazy `PHFetchResult` only while a full scan runs | Measured in PR 1 at 10k and 100k (open) | The observer retains a fetch result of every asset for the process lifetime |

Memory at any time: 20 MiB of SQLite page cache, of which the writer returns its 8 MiB when a scan ends, one ingest batch or closure, a ring of 64 change sets, at most 10,000 Apple change identifiers during a delta, and in Swift at most 16 pages per open window. None of these grows with the library. PhotoKit's own allocations are part of the measured footprint, not an excluded category.

Disk (estimate): the catalog part shrinks from about 105 MiB to about 75 MiB, because the asset JSON and its copy disappear and covering indexes arrive. The analysis tables keep their 50 MiB.

Disk (measured at epoch 11 with 10,000 Apple assets, realistic names and revisions, 256 dimensions): 827 bytes per photo, or 1,234 with analysis. Epoch 10 took 1,337 and 2,423.

## 8. Catalog lifecycle and delivery

### 8.1 No data migration (owner rule)

The catalog carries one constant, `CATALOG_EPOCH`, stored in `PRAGMA user_version`. It starts at 7, above today's schema version 6. `Catalog::open` compares it.

- A lower stored value deletes `catalog.sqlite3` with its `-wal` and `-shm` files, creates the schema from `schema.sql`, and lets the next refresh rescan.
- A higher stored value fails with `UNSUPPORTED_CATALOG_VERSION`, so an older binary never erases a newer catalog.
- Changes to the encoding of persisted identifiers also bump the epoch.
  Epoch 10 retires the previous analysis key format with no DDL change.
  Epoch 11 stores analysis identities and revisions as integers.
- Every change to `schema.sql` bumps the constant. `crates/suwop-catalog/schema.lock` records `<epoch> <sha256 of schema.sql>`, and a test fails when the hash changes and the epoch does not.

No step transforms rows, and no backup of the old file is kept. The reset drops these, which the owner accepts by rule:

- Connections and names. The owner adds them again. Keychain items of the old credential IDs stay until the app data is removed.
- App-protected membership. Photos protected in a dev build show in the ordinary gallery again. Apple hidden state and Immich locked or archived state live with their providers.
- Receipts. A copy that waited in `Copied` can no longer be completed as a Move. That is the safe direction, because no deletion is authorized without its receipt.
- Fingerprints, embeddings and the Apple change token. The first index, the analysis and one full Apple scan run again.

What this removes: the v6 tables and `migration-v1.sql` to `migration-v6.sql` with the `MIGRATIONS` loop, `upgrade_blob`, the `library-v1.json` import in `Store::read_versioned` and its entry in `LocalStore.prepareDirectories`, `reclaim_lance_files`, `reclaim_litert_files`, the `pending_cleanup` table, `workflow::migrate` with `migrate_connection_roster` and `convert_dates`, the `schema_version` field, the `CURRENT_SCHEMA_VERSION` gates, and `metadata::migrate_journal`. Journal families and fields that exist only to reconcile old data are not ported. The candidates are `immich_live_legacy_reconciliations`, `retired_credentials` and the singular `amazon_connection`, each confirmed in PR 7 by the module that owns it. The rule that a legacy or Copy receipt never authorizes deletion stays, because `TransferIntent` still defaults to `Copy`.

### 8.2 Delivery on one integration branch (owner rule)

There is no transition period. No mirror writes v6 and the target together, no state family flips one at a time, no debug flag or legacy view runs the old path beside the new one, and no runtime assert compares old and new results. The pure grouping and presence functions are test oracles in unit and property tests only.

- PR 0 raises the minimum OS to iOS 27 and macOS 27 on `main` and deletes the dead availability branches. The integration branch is cut after it lands.
- `rewrite/sqlite-catalog` is cut from `main`. Every plan PR targets it. `main` is merged into it after each landed PR, never rebased or force-pushed.
- Order: harness and baselines first, then the grouping repair with its oracle, then the grid at 100k on the device, then the write API and the read queries, then the core switch, then the app on windows, then streaming scans and Apple tokens, then deletion of everything old.
- Every PR keeps the repository hooks green. The pre-commit hook runs `make lint` and the pre-push hook runs `make test` (verified `.githooks/pre-commit`, `.githooks/pre-push`), which on macOS builds and tests the SwiftPM `SuwopShell` package. AGENTS.md forbids suppressing them. Only lanes that build the Xcode app may be red, from the core switch (PR 7) until the app switch (PR 8): Apple verify, iOS test build, iOS UI 1 to 3, VRT and PhotoKit, VRT gate, Flow review.
- The merge of `rewrite/sqlite-catalog` into `main` passes every gate and the device acceptance in §9.

`plan.md` holds the PR list, the dependency graph and each PR's checks.

### 8.3 Test migration

Measured at 9579ad2 with text patterns: `crates/suwop-core/tests` holds 649 `#[test]` functions in 93 files and `src` holds 310. Tests contain 65 `SavedLibrary {` literals, 77 `Model {` literals, 64 matches of the four storage effects and 240 `.state.` accesses. `src` contains 27 `SavedLibrary {` literals. The grounding counts 129+31 `SavedLibrary` and 152+31 `Model` constructions and about 17 shared fixture builders with broader patterns. In Swift, 27 files under `Tests/SuwopShellTests` read the full view through the real FFI.

Decision: `SavedLibrary` is deleted everywhere, tests included. Tests build catalogs through the public write API.

```rust
// crates/suwop-catalog/src/fixture.rs, feature "test-support"
pub struct CatalogFixture { /* pending writes */ }
impl CatalogFixture {
	pub fn new() -> Self;
	pub fn snapshot(self, snapshot: LibrarySnapshot) -> Self;          // scope, assets, albums
	pub fn receipt(self, receipt: TransferReceipt) -> Self;
	pub fn journal<R: JournalRecord>(self, record: R) -> Self;
	pub fn trash(self, scope: ScopeKey, items: Vec<TrashItem>) -> Self;
	pub fn connection(self, connection: ConnectionRecord) -> Self;
	pub fn kv<T: Serialize>(self, key: KvKey, value: T) -> Self;
	pub fn session(self, access: SessionAccess) -> Self;
	pub fn build(self) -> Arc<Catalog>;    // Catalog::open_temp, then one WriteTx through the public API
}
// crates/suwop-core/tests/common/library.rs
pub struct TestLibrary { pub catalog: Arc<Catalog>, pub model: Model }
impl TestLibrary { pub fn new(fixture: CatalogFixture) -> Self; /* typed readback helpers over ReadTx and queries */ }
```

- The fields of a `SavedLibrary` literal map one to one onto builder calls, because the element types (`LibrarySnapshot`, `TransferReceipt`, each journal record type) survive. `scripts/migrate_tests_246.py` (run with `uv run --no-project python`) rewrites the literals and the `Model` constructions. It is committed so a reviewer can rerun it. The shared fixture builders are ported by hand first.
- Assertions on `outcome.state` become reads of the rows or queries a user depends on: a receipt's phase, a journal record, an asset, a window's photos.
- Tests that match `Persist` to prove ordering are rewritten to inspect the catalog when the fake shell receives the external effect. That is the behavior a user depends on: the stage was saved before the submission.
- The SwiftPM bridge tests read through `LibraryQuery` instead of the full view.
- A script check compares `#[test]` counts per file before and after. Every drop is listed with its reason in the PR.
- Each stage family gets a mutation check. Swapping its stage write and its native call must fail a test. The script asserts the injection applied exactly once before it reads the result.

## 9. Done predicate

Done holds when all of the following hold on the release app. Device runs use an iPhone 14 Pro with iOS 27.2.1 and a synthetic 10,000-asset library, a synthetic 100,000-asset library, and the owner's real library. Mac runs use macOS 27.0.1. Simulator lanes use the iOS 27.2 runtime pinned in `VRT/environment.json`. Each scenario runs at least five times, and the report keeps the median, the spread and the limiter.

Scenarios:

- S1 cold start to first tiles with an unchanged Apple token.
- S2 scroll from top to bottom.
- S3 open a photo and page 50 photos.
- S4 one favorite toggle.
- S5 index 500 assets (25 checkpoints).
- S6 full Immich refresh with 100 changed assets.
- S7 one Move.
- S8 100 changes made in Photos while Suwop is in the background, then return to the foreground.
- S9 hide, unhide and delete one asset in Photos while Suwop is in the foreground.
- S10 first full Apple scan after an epoch reset.

Predicates:

1. **Memory does not follow the library.** In every scenario on the iPhone, peak `phys_footprint` at 100k minus peak at 10k is at most 48 MiB, with identical cache limits. `phys_footprint` includes PhotoKit's allocations in the process. No category is excluded.
2. **No library-sized payload.** The FFI byte counter shows no request or response over 256 KiB in S1 to S10, except scan and delta batches up to 512 KiB.
3. **Constant-cost operations are constant.** S4 uses at most 50 ms of process CPU and each S5 checkpoint at most 30 ms. For both, the 100k to 10k ratio is at most 1.5.
4. **Startup.** S1 reaches the first page of tiles, Apple tiles included, in at most 400 ms at 100k, with no full Apple scan in the trace.
5. **Scroll.** In S2, `GalleryPage` p95 is at most 16 ms end to end, and the main-actor delay probe has p95 at most 16 ms and no sample above 100 ms.
6. **Apple freshness.** S8 applies the 100 changes within 1 s of returning to the foreground. In S9 a hidden or deleted asset leaves the grid, and an unhidden asset returns, within 2 s of the change committing in Photos. S10's peak footprint stays within predicate 1.
7. **macOS.** S1, S4 and S9 pass on macOS 27.0.1 with the 100k synthetic library.
8. **Structure.** `ShellOperation` has no `Persist`, `ReadState`, `ReadStateVersioned` or `PersistIfCurrent`. `SavedLibrary` exists nowhere. `suwop-core/Cargo.toml` does not name `rusqlite`. `LibraryPresentationIndex.swift`, `CompactLibraryWire.swift` and `TimelineSectionCache.swift` do not exist. No Swift type stores `[UnifiedPhoto]` or `[StoredAsset]` beyond one page. No `PHFetchResult` is retained outside an open full scan. No `#available` or `@available` names an OS below iOS 27 or macOS 27.
9. **Correctness.** After S1 to S10 on the 100k library, `PRAGMA integrity_check` and `PRAGMA foreign_key_check` are clean, and a rebuild of `photo` from scratch equals the stored table. The oracle, crash-injection, validator and mutation suites pass.
10. **Gates.** On the merge head of `rewrite/sqlite-catalog` into `main`: `make check`, `make apple-build`, `make vrt`, `make integration`, the iOS UI lanes and every hosted CI lane pass. Local checks, hosted CI and device acceptance are reported separately, as AGENTS.md requires.

## 10. Alternatives and risks

### Alternatives considered

- **A1. Crux role.** Chosen: direct storage port, Crux for external effects. Rejected: storage as effects, a storage trait with a fake, dropping Crux (§3.3).
- **A2. Where catalog code lives.** Chosen: a bottom crate. Rejected: a module inside `suwop-core`, which lets any core module write SQL. Rejected: inverting `suwop-local-store` in place, which forces its analysis half to move in the first PR.
- **A3. Unified photos.** Chosen: a materialized table repaired per transaction by the existing pure function on a closed dirty set. Rejected: query-time grouping with recursive SQL, because every page would pay for it and the name rule's uniqueness condition is not an equivalence. Rejected: group IDs in memory, still library-sized and rebuilt at every start. Rejected: candidate A's augmented AVL rank trees and prepared query tables, because they add a second ordering structure that must agree with SQL before any measurement shows that anchors fail.
- **A4. Grid paging.** Chosen: position inside a section with keyset anchors, and paged section headers. Rejected: plain `OFFSET`, whose cost grows with the offset. Rejected: a pure keyset, which cannot jump to an arbitrary scroll position. Rejected: a per-window table of positions, which one favorite toggle could rewrite wholesale.
- **A5. Text search.** Chosen: `instr` over `photo_text`, which keeps today's exact substring behavior for any token length and for Japanese text. Fallback: if text search misses 150 ms p95 at 100k on the device, add an FTS5 trigram table as an index over the same column and keep `instr` as the exact filter. FTS5 is compiled into the bundled SQLite (verified `libsqlite3-sys-0.40.0/build.rs:177`).
- **A6. Session availability.** Chosen: a query-time gate. Rejected: writing `Unavailable` into rows, O(N) writes per launch.
- **A7. Journals.** Chosen: one generic table with JSON bodies and extracted fences, names, references and attempt IDs. Rejected: a table per family, about a dozen schemas and 294 call sites for no query benefit.
- **A8. Invalidation.** Chosen: a sequence number in the call envelope plus a pull. Rejected: a C callback from Rust, which adds `unsafe` function pointers and a second thread entering Swift. Rejected: SQLite update hooks, which report rows, not query meaning.
- **A9. Delivery.** Chosen (owner rule): one integration branch with direct replacement. Rejected: C's mirror with per-family flips, B's wide switch with an O(N) legacy view, and A's shadow host activated at the end with a v6 converter.
- **A10. Apple freshness.** Chosen (owner rule): persistent change tokens, triggered by the iOS 27 persistent-changes observer. Rejected: a full scan at every launch and change (O(N) PhotoKit work each time). Rejected: today's observer with a retained fetch result of every asset. Kept as a fallback trigger: a 60 s token poll.
- **A11. Test fixtures.** Chosen: `CatalogFixture` through the public write API. Rejected: keeping `SavedLibrary` as a test-only fixture with a reverse `dump` (C), which keeps a whole-library shape alive and invites whole-library assertions. Rejected: the v6 importer as the fixture builder (B), which no longer exists.

### Top risks and how the plan retires them early

- **R1. Incremental unification diverges from the full function.** PR 3, before any reader depends on it: the seeded oracle compares whole tables, IDs included, after every generated event.
- **R2. The SwiftUI grid with 100,000 positions scrolls badly or jumps.** PR 4 measures it on the iPhone with iOS 27.2.1 before any write path moves. If the scroll gate fails, the grid becomes a `UICollectionView` host behind the same `PhotoWindow`, and the query protocol does not change.
- **R3. A pathological dirty closure.** PR 1 records the largest closure on the synthetic and the real library, and PR 3 exports the counter. Above 5,000 assets the plan adds A's disk-backed union-find.
- **R4. Persistent changes miss hide, unhide or delete, or the iOS 27 observer does not fire.** The PR 1 spike answers both on the device. A missing signal falls back to a 60 s token poll. A missing hide or unhide turns every check point into a full streamed scan, which bounds memory but not time, and goes to the owner.
- **R5. `synchronous=FULL` commits make a first index or scan slow on the device.** PR 1 measures commit latency on the phone. Batch sizes are one constant each.
- **R6. The test migration hides regressions.** Assertions move to user-observable rows, per-file test counts are checked, and stage-order mutations must fail.
- **R7. OD-A to OD-C change what the owner sees.** §11 lists them. VRT baselines change only through an explicit `make vrt-record` after the owner reviews PR 8.
- **R8. A private session model hides a library-sized collection.** PR 7 audits each `Model` field against §1, and done predicate 1 catches a miss.
- **R9. The integration branch drifts from `main`.** `main` is merged after each PR. PRs 1 and 2 run in parallel, as do PRs 4 and 5, and PR 10 runs beside PRs 8 and 9. The app is red only from PR 7 to PR 8.
- **R10. The Immich visibility fence reads session and witness state.** Conditional fence rows (§2.4), checked in PR 5 by equality with `ContentAccess::new`.

## 11. Owner decisions

The owner accepted every recommendation below on 2026-12-12. Each decision names the PR that encodes it and what switching costs later. The owner reviews the visible ones in PR 8.

**Settled by the owner:** Apple freshness (§6.2), no transition period (§8.2), no data migration (§8.1), minimum OS iOS 27 and macOS 27.

**OD-A. Grouping while a scope is unavailable** (C B1, B D1).
Premises. Stack and name joins use only scopes that are current in this session (verified `display_catalog.rs:27-31`, `:39-40`). They never authorize transfers, deletion or verified presence (verified `display_catalog.rs:1-2`). With tokens, Apple is unavailable only from launch to the first check, during a full-scan fallback and after an authorization change. Immich scopes are unavailable from launch until their refresh.
Options. (a) Group by the persisted inventory, so joins stay while a scope is unavailable. (b) Exact parity: an availability flip regroups every closure with a stack or name edge in that scope, O(scope) per flip and twice per launch for Immich.
Trade-offs. (a) shows a join that today would briefly dissolve. (b) costs O(N) writes per launch.
Recommendation: (a). Encoded in PR 3. Switching later adds a background regroup on flips.

**OD-B. Derived fields while the Apple gate is closed** (C B2, graft 11).
Premises. §2.4 states the rule. Only the sort key (`sort_instant`, `local_day`, `sort_name`) of a mixed photo may reflect a gated Apple member. Names, badges, counts, flag filters and any text come from presentable members only.
Options. (a) That rule. (b) Also take the sort key from presentable members, through second sort columns and covering indexes (about 8 MiB and one more index write per photo change, estimate). (c) C's original: sort key and flags from the full group. That lets a flag filter's total count a photo because of a gated member, so it is not offered as a recommendation.
Trade-offs. Under (a) a mixed photo can sit at its Apple member's date while the gate is closed, which reveals that some member has that date. (b) removes that at a storage and write cost.
Recommendation: (a), because with token checks the gate is rarely closed. Encoded in PR 3 (columns) and PR 6 (predicates).

**OD-C. Tie order** (C B3, B D8).
Premises. Ties among equal sort keys break today by the joined member-key string. The target breaks them by `photo.id` in the sort's direction.
Options. (a) Accept. (b) Store the joined key string as a tie column, widening every sort index.
Recommendation: (a). VRT baselines for equal-date photos are re-recorded in PR 8 after review.

**OD-D. Calendar boundaries** (C OD-2, B D7).
Premises. `TimelineSectionCache` groups with `Calendar.current` (verified `Sources/SuwopShell/TimelineSectionCache.swift:67`).
Options. (a) Rust buckets by Gregorian day, month and year in the zone Swift reports, and Swift formats headings with its calendar. (b) Swift sends section boundary instants for its calendar and Rust counts between them.
Trade-offs. (a) differs from today only for a calendar whose months are not Gregorian. (b) keeps parity but puts grouping logic in Swift.
Recommendation: (a). Encoded in PR 4.

**OD-E. File protection with long-lived connections** (C OD-3).
Premises. The catalog uses `completeUntilFirstUserAuthentication`. Today each call opens and closes the database. The target keeps four connections open, and analysis runs while the device may be locked.
Options. (a) Keep the class. (b) Use `complete` and close every connection when protected data becomes unavailable.
Trade-offs. (b) protects names, dates and locations at rest while locked, but stops analysis under lock and adds a path where a lock arrives mid-transaction and must end as `CommitError::Unknown`.
Recommendation: (a) for this rewrite. Encoded in PR 3.

**OD-F. Preview preference across launches** (B D6, C keeps it per session).
Premises. `Model.preview_preferences` is session-only today. The preferred member supplies the displayed date, which orders the photo.
Options. (a) Per session, as today. `recover_open` deletes the rows and recomputes those photos, O(preferences). (b) Persist the preference.
Trade-offs. (a) keeps today's behavior, including a photo moving back at relaunch. (b) is a product change.
Recommendation: (a), to keep the rewrite behavior-neutral. Switching later is one table flag. Encoded in PR 5.

**OD-G. Semantic search results per asset or per photo** (graft 10).
Premises. Today the engine returns up to 100 raw asset hits, Swift asks for 20, and the view shows one row per asset hit.
Options. (a) Per asset, as today. (b) Group hits by photo before top-K.
Recommendation: (a). Encoded in PR 6.

**OD-H. Thumbnail precache set** (C OD-4).
Premises. Swift precaches about 96 tiles ahead from its full row list. In the target it holds only pages.
Options. (a) Precache the tiles of the pages Swift holds. (b) A Rust `PrefetchHint` query.
Decision (2026-12-16). Swift keeps the scroll policy. Metadata remains paginated
at 256 tiles per page and at most 16 resident pages. For thumbnails, request
only intersecting 32-tile blocks for visible rows, one row before and two
rows after. Release blocks as they leave that range, even when the metadata
page stays cached. Empty viewports release all demand. This limits decoding
and memory pressure at the cost of possible loading placeholders after jumps.
At most eight thumbnail loads run at once.

**OD-I. Album and collection change observation** (C OD-5).
Premises. PhotoKit reports collection changes in the same persistent changes (`changeDetailsForObjectType:` for collections). Today Swift reloads all albums on a change.
Options. (a) Keep the reload, ingested in batches. (b) Collection deltas from persistent changes.
Recommendation: (a) now, and decide (b) with the PR 9 device data.
