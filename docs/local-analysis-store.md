# Local catalog and model-specific vector indexes

The application persists metadata to `Application Support/Suwop/catalog.sqlite3`.
Rust opens the catalog through `suwop-repository` and commits asset and outbox
changes together. SQLite uses WAL and FULL synchronization. Workers use
separate connections for analysis writes. Metadata commits do not acquire the
analysis lock. A development build recreates an older catalog, losing settings,
protection and journals. It refuses a newer catalog. Use disposable roots for tests.
Back up SQLite using its online backup mechanism (or close the app and copy the
DB together with any WAL). A live database file alone can miss committed changes.
On iOS the catalog directory and existing database and sidecars use
`completeUntilFirstUserAuthentication`. New SQLite files inherit the directory's
protection, so analysis can run while locked after the first unlock.

The native adapter excludes only the `models/` and `analysis/` directories from
Apple device/iCloud backups, including existing installations. The catalog and
its WAL remain eligible, so index vectors (about `dimensions + 4` bytes per photo)
are part of catalog backups.
After restoring a backup without the model, download it again; **Rebuild**
recreates the index from the preserved catalog and original sources.

## Data separation

- The catalog keeps operation records in `journal` and transfer receipts in
  `receipt`. The indexed `asset.analysis_id` and
  `analysis_revision` link rows to jobs; `analysis_ready` marks the eligible ones.
  Workers load a bounded batch of source records through the catalog. The
  current provider, scope, native identifier, revision, eligibility and connection
  are checked together before the native adapter can use an inference input.
- SQLite `models`, `generations`, `jobs` and `shards` form a durable outbox. A job
  identifies a provider/scope/asset, its revision and its model generation.
  Temporary vector bytes live in `embedding_vectors`, separate from durable job
  history, and are deleted in the transaction that publishes their shard.
  The worker reclaims up to 256 free pages per idle checkpoint.
- Model identity hashes name, immutable version, preprocessing, rendition and
  dimension count. Record preprocessing/token budget/quantization in that identity.
  Original and retouched images must use different rendition identities.
- `index_vectors` stores one int8 code vector and its float scale per published
  job, tagged with its shard. Vector rows, shard state and job state commit in one
  SQLite transaction; there is no second store to reconcile. No user-provided
  identifier enters SQL. Vector analysis never authorizes file deletion or proves
  byte-identical duplicates.

A generation is searchable only after every current job is materialized or explicitly excluded by the provider. Rebuilds
retain the previous active generation until an atomic publication transaction.
During incremental updates, existing published shards remain searchable. Queries
scan only done jobs of the active generation; catalog commits mark jobs for changed
or removed revisions obsolete in the same transaction, and each returned hit is
rechecked against its current revision. Removed or changed photos cannot reappear
from old vectors. Old generations can be removed with `prune`; it preserves both
active and latest generations and only drops shards owned by the manifest.
Rebuilding temporarily needs storage for both generations.

## Resource policy and interruption

Default per-generation managed budget: 128 MiB working estimate and at most 512
vectors in a batch. Valid working budgets are 64–512 MiB, row limits 1–512. The
budget's cache fields are still validated for API compatibility but no longer size
an engine cache. Admission estimates 16 copies of each vector plus per-row overhead.
Index writes and pruning share an advisory file lock, including across processes;
searches and metadata commits do not take it. A search reads the active generation,
its vectors and its hits in one SQLite read snapshot, so a concurrent publication or
prune cannot leave it scanning a removed generation. There is one background worker per
open catalog, which retires after inactivity.

These are **managed buffer/admission bounds, not a strict process RSS cap**.
Allocator overhead and model inference cannot be hard-capped by this API. Multiple
independent catalogs also have separate budgets. iOS cannot isolate inference in a
child process. The native inference provider has its own model, image decode and
activation budget and stops scheduling on memory pressure. Do not interpret the
defaults as proof that a device can run a particular model.

Search is exact: a single SQLite scan computes each stored vector's distance to the
query and keeps the best `limit` rows. Vectors are stored as symmetric per-vector
int8 codes; queries stay float32. The reported distance is the squared L2 distance
between unit vectors (`2 - 2 * cosine`), the ordering the former index returned.
Storage is `dimensions + 4` bytes per vector plus SQLite row overhead, a quarter of
raw float32 and about an eighth of the former FLAT index, which kept a second copy.
On a 1,000-photo COCO sample, int8 codes kept 98% of exact float32 top-10 results
and changed top-1 accuracy by at most one percentage point
([evidence](evidence/vector-store-20261024/)). A synthetic M1 Max measurement of
the release Rust search took about 13 ms for 20,000 and 60 ms for 100,000
256-dimensional vectors. Phones are slower; measure on a device before claiming
latency. Much larger collections would need a different index.

`pause` stops scheduling the latest generation. A claimed shard is not published
while paused; its staged vectors stay in the outbox and `resume` replays it.
Publication writes index rows with `INSERT OR REPLACE`, so a replay never duplicates
them. Completed shards are retained. After replacement publication, the Rust worker
reclaims retired generations one shard per checkpoint, preserving the active and
latest generations; each shard's vectors and manifest entry leave in one
transaction. An index write error pauses the generation and exposes its error in status.
Interrupted deletion/transfer journals remain independent and are never replayed
by this worker. Index buffers are released after publication; obsolete-generation
vectors are released by pruning. There is no automatic original-file deletion.

## Native provider API

C ABI utility action 15 accepts `{ "root": "<private absolute directory>",
"command": { "type": "..." } }`. `SuwopShell.LocalStore.call` schedules this API
outside Swift's cooperative executor. Action 15 accepts analysis commands with camelCase fields.

| Command | Fields | Result |
|---|---|---|
| register | model, budget | stable model key (idempotent registration) |
| pending | modelKey, limit (1–32) | jobs awaiting embeddings |
| submit | modelKey, embeddings (`jobId`, `vector`) | durable enqueue |
| skip | modelKey, jobId, reason | exclude unsupported/undecodable media from this generation |
| status | — | generation, progress, budget, paused error |
| pause / resume | modelKey | durable state change |
| rebuild | modelKey, budget | new generation; old stays searchable |
| search | modelKey, vector, limit (1–100) | asset/revision/distance |
| prune | — | number of removed retired shards |

`submit` validates dimension, finite values and nonzero norm, then L2-normalizes.
Delivery is idempotent; stale source revisions/generations are rejected. Providers
must also L2-normalize the same truncated query dimensions. The original library
works without registering a model or downloading weights. The optional native
provider and search screen are described in [EmbeddingGemma 2](embeddinggemma2.md).

Current content visibility is projected through Rust `ContentAccess`: hidden,
protected, removed and unknown-visibility Apple assets are excluded. This also
invalidates jobs/results when visibility changes. Vectors of obsolete jobs remain
in the catalog until their shard or generation is pruned. SQLite uses
`secure_delete=FAST` to scrub deleted content without additional page I/O. This
does not erase old WAL frames, freelist pages or backups. Hiding an asset is not
secure erasure. Similarity results are candidates and never authorize deletion.

## Reclaiming derived data

The idle worker also reclaims a manifest-owned shard in an active/latest generation
once no jobs reference it. This handles same-revision photos returning after a
startup availability refresh without accumulating another index on every launch.
Cleanup shares the analysis lock with publication, drops at most one shard per
checkpoint, and removes its vectors and manifest entry together. A shard with any
job reference is retained. Obsolete jobs without a shard are deleted after that,
up to 512 per checkpoint, and take their vectors out of shards that remain.

Before it retires, the worker truncates the write-ahead log of the catalog, which
otherwise keeps its largest size (up to 64 MB) on disk. It never waits for a reader
or a writer; a later idle moment retries.

Obsolete jobs that still reference a shard keep the scope and the identity of
their source. A complete, timestamped scan for the matching scope can
detach those references after removal or a revision change. A limited scan
cannot confirm removal. Removing a connection detaches them at once. Reclaiming derived data never authorizes deletion of a
photo original. Published vectors are stored in `index_vectors`.
