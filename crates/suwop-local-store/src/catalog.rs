use crate::{Result, digest, error};
#[cfg(feature = "test-support")]
use crate::{
    catalog_assets, catalog_rows,
    catalog_rows::{invalid, io_error},
};
use rusqlite::Connection;
#[cfg(feature = "test-support")]
use rusqlite::{OptionalExtension, params};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use suwop_catalog::model::StoredAsset;
#[cfg(feature = "test-support")]
use suwop_core::app::CatalogFixture;

#[cfg(feature = "test-support")]
const MIGRATIONS: &[(i64, &str)] = &[
    (1, include_str!("migration-v1.sql")),
    (2, include_str!("migration-v2.sql")),
    (3, include_str!("migration-v3.sql")),
    (4, include_str!("migration-v4.sql")),
    (5, include_str!("migration-v5.sql")),
    (6, include_str!("migration-v6.sql")),
];
#[cfg(feature = "test-support")]
const CATALOG_VERSION: i64 = MIGRATIONS[MIGRATIONS.len() - 1].0;
pub(crate) const UNSUPPORTED_CATALOG_VERSION: &str = "Unsupported local catalog version";

#[derive(Debug)]
pub struct Store {
    pub(crate) root: PathBuf,
    pub(crate) db: Connection,
    pub(crate) catalog: Option<std::sync::Arc<suwop_catalog::Catalog>>,
}
#[cfg(feature = "perf")]
static COMMIT_MS: std::sync::Mutex<Vec<f64>> = std::sync::Mutex::new(Vec::new());

impl Store {
    #[cfg(feature = "test-support")]
    pub fn read_v6(path: &Path) -> Result<CatalogFixture> {
        let mut db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(io_error)?;
        let tx = db.transaction().map_err(io_error)?;
        let version: i64 = tx
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(io_error)?;
        if version != 6 {
            return Err(UNSUPPORTED_CATALOG_VERSION.into());
        }
        let (journal, _) = current(&tx)?.ok_or("Missing catalog state")?;
        catalog_rows::read(&tx, &journal)
    }

    #[cfg(feature = "perf")]
    #[must_use]
    pub fn take_commit_ms() -> Vec<f64> {
        COMMIT_MS
            .lock()
            .map_or_else(|_| Vec::new(), |mut samples| std::mem::take(&mut *samples))
    }

    pub(crate) fn open_analysis(root: &Path) -> Result<Self> {
        let catalog = suwop_catalog::Catalog::open(root).map_err(|e| match e {
            suwop_catalog::StoreError::UnsupportedCatalogVersion => UNSUPPORTED_CATALOG_VERSION,
            _ => "Local catalog could not be opened",
        })?;
        let mut store = Self::open_existing(root)?;
        store.catalog = Some(catalog);
        Ok(store)
    }
    #[cfg(feature = "test-support")]
    pub fn open(root: &Path) -> Result<Self> {
        Self::open_impl(root, true)
    }
    pub(crate) fn open_existing(root: &Path) -> Result<Self> {
        Self::open_impl(root, false)
    }
    fn open_impl(root: &Path, create: bool) -> Result<Self> {
        if create {
            std::fs::create_dir_all(root).map_err(error)?;
        }
        let root = root.canonicalize().map_err(error)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700))
                .map_err(error)?;
        }
        let mut flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE;
        if create {
            flags |= rusqlite::OpenFlags::SQLITE_OPEN_CREATE;
        }
        let db = Connection::open_with_flags(root.join("catalog.sqlite3"), flags).map_err(error)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(
                root.join("catalog.sqlite3"),
                std::fs::Permissions::from_mode(0o600),
            )
            .map_err(error)?;
        }
        db.busy_timeout(Duration::from_secs(5)).map_err(error)?;
        let version: i64 = db
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(error)?;
        if version == suwop_catalog::CATALOG_EPOCH {
            db.execute_batch("PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON; PRAGMA cache_size=-2048; PRAGMA secure_delete=FAST;
            CREATE TEMP VIEW assets AS SELECT analysis_id AS id, revision FROM asset WHERE analysis_id IS NOT NULL;").map_err(error)?;
            return Ok(Self {
                root,
                db,
                catalog: None,
            });
        }
        #[cfg(feature = "test-support")]
        if create || version == CATALOG_VERSION {
            return Self::open_offline(root, db, version);
        }
        Err(UNSUPPORTED_CATALOG_VERSION.into())
    }
    #[cfg(feature = "test-support")]
    fn open_offline(root: PathBuf, mut db: Connection, version: i64) -> Result<Self> {
        if version > CATALOG_VERSION {
            return Err(UNSUPPORTED_CATALOG_VERSION.into());
        }
        if version == 0 {
            // Set this before WAL initializes the database header.
            db.execute_batch("PRAGMA auto_vacuum=INCREMENTAL;")
                .map_err(error)?;
        }
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON; PRAGMA cache_size=-2048; PRAGMA secure_delete=FAST;").map_err(error)?;
        let version = if version == 0 {
            initialize_catalog(&mut db)?
        } else {
            version
        };
        // Each step re-reads the version inside its own write transaction, so a
        // concurrent opener that already migrated is not migrated twice.
        for &(to, sql) in MIGRATIONS {
            if version < to {
                migrate(&mut db, to - 1, sql)?;
            }
        }
        // Retried on every open until every former Lance file is gone.
        let pending: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM pending_cleanup WHERE name='lance-files')",
                [],
                |r| r.get(0),
            )
            .map_err(error)?;
        reclaim_litert_files(&root.join("models"));
        if pending && reclaim_lance_files(&root.join("analysis")) {
            db.execute("DELETE FROM pending_cleanup WHERE name='lance-files'", [])
                .map_err(error)?;
        }
        Ok(Self {
            root,
            db,
            catalog: None,
        })
    }
    /// Reclaim at most 256 free pages between analysis checkpoints, without a full rebuild.
    pub(crate) fn compact(&self) -> Result<bool> {
        let mode: i64 = self
            .db
            .query_row("PRAGMA auto_vacuum", [], |r| r.get(0))
            .map_err(error)?;
        if mode != 2 {
            return Ok(false);
        }
        let before: i64 = self
            .db
            .query_row("PRAGMA freelist_count", [], |r| r.get(0))
            .map_err(error)?;
        if before == 0 {
            return Ok(false);
        }
        {
            let mut statement = self
                .db
                .prepare("PRAGMA incremental_vacuum(256)")
                .map_err(error)?;
            let mut rows = statement.query([]).map_err(error)?;
            while rows.next().map_err(error)?.is_some() {}
        }
        let after: i64 = self
            .db
            .query_row("PRAGMA freelist_count", [], |r| r.get(0))
            .map_err(error)?;
        Ok(after < before)
    }
}
#[cfg(feature = "test-support")]
impl Store {
    /// Import once, inside the new database transaction; keep the legacy file intact.
    pub fn read(&mut self) -> Result<Option<CatalogFixture>> {
        self.read_versioned().map(|versioned| versioned.state)
    }
    /// Metadata and the analysis outbox commit together. Never takes the analysis lock.
    pub fn persist(&mut self, state: &CatalogFixture) -> Result<()> {
        self.save(state, false, None).map(|_| ())
    }
    /// Read the journal, its revision, and the catalog rows from one SQLite snapshot.
    pub fn read_versioned(&mut self) -> Result<VersionedLibrary> {
        if let Some(library) = self.read_committed()? {
            return Ok(library);
        }
        let path = self.root.join("library-v1.json");
        if path.try_exists().map_err(io_error)? {
            if path.metadata().map_err(io_error)?.len() > 16 << 20 {
                return Err("Legacy catalog exceeds bridge capacity".into());
            }
            let raw =
                serde_json::from_slice(&std::fs::read(path).map_err(io_error)?).map_err(invalid)?;
            let state = suwop_core::v6::migrate(raw)?;
            self.save(&state, true, None)?;
        }
        Ok(self.read_committed()?.unwrap_or_else(|| VersionedLibrary {
            revision: row_revision(None),
            state: None,
        }))
    }
    fn read_committed(&mut self) -> Result<Option<VersionedLibrary>> {
        let tx = self.db.transaction().map_err(io_error)?;
        let current = current(&tx)?;
        current
            .map(|(journal, revision)| {
                Ok(VersionedLibrary {
                    revision: row_revision(Some(revision)),
                    state: Some(catalog_rows::read(&tx, &journal)?),
                })
            })
            .transpose()
    }
    pub fn persist_if_current(&mut self, revision: &str, state: &CatalogFixture) -> Result<bool> {
        self.save(state, false, Some(revision))
    }
    fn save(
        &mut self,
        state: &CatalogFixture,
        import_only: bool,
        expected: Option<&str>,
    ) -> Result<bool> {
        let tx = self
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(io_error)?;
        let current = current(&tx)?;
        if import_only && current.is_some() {
            return Ok(false);
        }
        if expected.is_some_and(|expected| {
            expected != row_revision(current.as_ref().map(|(_, revision)| *revision))
        }) {
            return Ok(false);
        }
        if state.schema_version != suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION {
            return Err("Catalog writes require the current schema".into());
        }
        // Every writer, including old non-CAS workflows, must preserve the
        // durable journal. Reject stale state rather than silently merging it.
        let before = current
            .as_ref()
            .map(|(journal, _)| {
                suwop_core::v6::migrate(serde_json::from_str(journal).map_err(invalid)?)
            })
            .transpose()?
            .unwrap_or_else(|| CatalogFixture {
                schema_version: suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION,
                ..CatalogFixture::default()
            });
        if import_only {
            // Historical backup import is not a newly issued provider attempt.
            suwop_core::immich_live_writes::validate_library(state)?;
        } else {
            suwop_core::immich_live_writes::validate_transition(&before, state)?;
        }
        write_journal(&tx, state)?;
        let headers_changed = catalog_rows::write(&tx, state)?;
        let (inventory_changed, projection) = catalog_assets::write(&tx, state, false)?;
        let (changed, removed) = write_projection(&tx, projection)?;
        let changed_ids = serde_json::to_string(&changed).map_err(io_error)?;
        if !changed.is_empty() {
            tx.execute("INSERT OR IGNORE INTO analysis_asset_keys SELECT a.id,json_extract(a.json,'$.key') FROM json_each(?1) c CROSS JOIN assets a ON a.id=c.value", [&changed_ids]).map_err(io_error)?;
        }
        // A changed/disappeared source cannot accept an old model result.
        // Explicit exclusions belong to this generation and revision, even while
        // visibility is unavailable. Only a new revision or rebuild retries them.
        if !changed.is_empty() || !removed.is_empty() {
            let removed_ids = serde_json::to_string(&removed).map_err(io_error)?;
            super::jobs::obsolete_changed(&tx, &changed_ids, &removed_ids)?;
            tx.execute(
                "DELETE FROM embedding_vectors WHERE job IN (
                 SELECT id FROM jobs WHERE state='obsolete' AND asset IN (
                    SELECT value FROM json_each(?1) UNION ALL SELECT value FROM json_each(?2)))",
                params![changed_ids, removed_ids],
            )
            .map_err(io_error)?;
            if !removed.is_empty() {
                tx.execute(
                    "DELETE FROM analysis_asset_keys WHERE id IN (SELECT value FROM json_each(?1))
                     AND NOT EXISTS (SELECT 1 FROM jobs j WHERE j.asset=analysis_asset_keys.id AND j.shard IS NOT NULL)",
                    [&removed_ids],
                ).map_err(io_error)?;
            }
        }
        if headers_changed || inventory_changed || !changed.is_empty() || !removed.is_empty() {
            super::presence::detach_confirmed_removed(&tx, state)?;
        }
        if !changed.is_empty() {
            super::jobs::enqueue_changed(&tx, &changed_ids)?;
        }
        super::jobs::reopen_ready_generations(&tx)?;
        #[cfg(feature = "perf")]
        let start = std::time::Instant::now();
        tx.commit().map_err(io_error)?;
        #[cfg(feature = "perf")]
        if let Ok(mut samples) = COMMIT_MS.lock() {
            samples.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        Ok(true)
    }
}
#[cfg(feature = "test-support")]
/// The former LiteRT-LM weights, partial download and XNNPACK caches. Their names are
/// fixed and never recreated, so each open removes only these files; others are kept.
fn reclaim_litert_files(directory: &Path) {
    const MODEL: &str = "embeddinggemma-2-text-vision-440m.litertlm";
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let owned = name == MODEL
            || name == "embeddinggemma-2.installing"
            || (name.starts_with(&format!("{MODEL}_")) && name.ends_with(".xnnpack_cache"));
        if owned && entry.file_type().is_ok_and(|kind| kind.is_file()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}
/// Former Lance index files are unreadable derived data. Keep the directory itself:
/// the native adapter owns its backup exclusion attribute. Returns whether nothing
/// remains to reclaim.
#[cfg(feature = "test-support")]
fn reclaim_lance_files(directory: &Path) -> bool {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(e) => return e.kind() == std::io::ErrorKind::NotFound,
    };
    let mut complete = true;
    for entry in entries {
        let Ok(entry) = entry else {
            complete = false;
            continue;
        };
        let path = entry.path();
        let removed = if path.is_dir() {
            std::fs::remove_dir_all(path)
        } else {
            std::fs::remove_file(path)
        };
        complete &= removed.is_ok();
    }
    complete
}
#[cfg(feature = "test-support")]
fn initialize_catalog(db: &mut Connection) -> Result<i64> {
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(error)?;
    let version = tx
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(error)?;
    if version != 0 {
        return Ok(version);
    }
    for &(_, sql) in MIGRATIONS {
        tx.execute_batch(sql).map_err(error)?;
    }
    // Fresh catalogs have no legacy index to reclaim. Commit this together with the schema.
    tx.execute("DELETE FROM pending_cleanup WHERE name='lance-files'", [])
        .map_err(error)?;
    tx.commit().map_err(error)?;
    Ok(CATALOG_VERSION)
}

#[cfg(feature = "test-support")]
fn migrate(db: &mut Connection, from: i64, sql: &str) -> Result<()> {
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(error)?;
    let current: i64 = tx
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(error)?;
    if current == from {
        tx.execute_batch(sql).map_err(io_error)?;
        if from == 5 {
            upgrade_blob(&tx)?;
        }
    }
    tx.commit().map_err(io_error)
}
pub(crate) fn asset_id(asset: &StoredAsset) -> Result<String> {
    Ok(digest(
        serde_json::to_vec(&asset.key).map_err(|_| "Local catalog data is invalid")?,
    ))
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;

    #[test]
    fn worker_open_leaves_pre_v6_catalog_untouched() -> Result<()> {
        let root = tempfile::tempdir().map_err(error)?;
        let db = Connection::open(root.path().join("catalog.sqlite3")).map_err(error)?;
        db.pragma_update(None, "user_version", 5).map_err(error)?;
        assert_eq!(
            Store::open_existing(root.path()).err().as_deref(),
            Some(UNSUPPORTED_CATALOG_VERSION)
        );
        assert_eq!(
            db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                .map_err(error)?,
            5
        );
        Ok(())
    }

    #[test]
    fn catalog_connections_use_fast_secure_delete() -> Result<()> {
        let root = tempfile::tempdir().map_err(error)?;
        for store in [
            Store::open(root.path())?,
            Store::open_existing(root.path())?,
        ] {
            let mode = store
                .db
                .pragma_query_value(None, "secure_delete", |row| row.get::<_, i64>(0))
                .map_err(error)?;
            assert_eq!(mode, 2);
        }
        Ok(())
    }

    #[test]
    fn late_legacy_import_does_not_replace_a_committed_catalog() -> Result<()> {
        let root = tempfile::tempdir().map_err(error)?;
        let mut store = Store::open(root.path())?;
        let current = CatalogFixture {
            schema_version: suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION,
            apple_scope: "newer".into(),
            ..CatalogFixture::default()
        };
        store.persist(&current)?;
        let old = CatalogFixture {
            apple_scope: "legacy".into(),
            ..current
        };
        store.save(&old, true, None)?;
        assert_eq!(store.read()?.ok_or("missing library")?.apple_scope, "newer");
        Ok(())
    }

    /// Analysis jobs are the cross product of models and `assets` rows. With no
    /// native embedding source for Amazon, its photos must never become rows.
    #[test]
    fn amazon_assets_never_enter_the_analysis_queue() -> Result<()> {
        use suwop_catalog::model::{
            AppleVisibility, AssetKey, LibrarySnapshot, Provider, ScanAccess,
        };
        let root = tempfile::tempdir().map_err(error)?;
        let mut store = Store::open(root.path())?;
        let mut connection = suwop_core::amazon::Connection::provisional("credential")?;
        connection.owner_id = "owner".into();
        connection.scope = "amazon.co.jp|owner".into();
        connection.root_id = "root".into();
        let node: suwop_core::amazon::Node = serde_json::from_value(serde_json::json!({
            "id":"photo","name":"photo.jpg","ownerId":"owner",
            "modifiedDate":"2026-10-23T00:00:00Z","status":"AVAILABLE",
            "contentProperties":{"size":3,"md5":"900150983cd24fb0d6963f7d28e17f72",
                "contentType":"image/jpeg"}
        }))
        .map_err(error)?;
        let amazon = node.record(&connection);
        let mut apple = amazon.clone();
        apple.key = AssetKey {
            provider: Provider::Apple,
            scope: "apple".into(),
            asset_id: "source".into(),
        };
        apple.apple_visibility = AppleVisibility::Visible;
        let snapshot = |provider, scope: &str, asset| LibrarySnapshot {
            provider,
            scope: scope.into(),
            assets: vec![asset],
            access: ScanAccess::Full,
            scanned_at: Some(1.0),
        };
        let state = CatalogFixture {
            schema_version: suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION,
            apple_scope: "apple".into(),
            snapshots: vec![
                snapshot(Provider::Apple, "apple", apple),
                snapshot(Provider::Amazon, &connection.scope, amazon),
            ],
            amazon_connections: vec![connection.clone()],
            amazon_connection: Some(connection),
            ..CatalogFixture::default()
        };
        store.persist(&state)?;
        let providers: Vec<String> = store
            .db
            .prepare("SELECT json_extract(json,'$.key.provider') FROM assets")
            .map_err(error)?
            .query_map([], |r| r.get(0))
            .map_err(error)?
            .collect::<std::result::Result<_, _>>()
            .map_err(error)?;
        assert_eq!(providers, ["apple"]);
        Ok(())
    }
}

#[cfg(feature = "test-support")]
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionedLibrary {
    pub revision: String,
    pub state: Option<CatalogFixture>,
}
#[cfg(feature = "test-support")]
fn row_revision(revision: Option<i64>) -> String {
    revision.map_or_else(
        || "absent:v1".into(),
        |revision| format!("commit:v1:{revision}"),
    )
}

#[cfg(feature = "test-support")]
fn current(db: &Connection) -> Result<Option<(String, i64)>> {
    db.query_row(
        "SELECT journal,revision FROM library_state WHERE id=1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
    .map_err(io_error)
}

#[cfg(feature = "test-support")]
fn write_journal(db: &Connection, state: &CatalogFixture) -> Result<()> {
    db.execute(
        "INSERT INTO library_state(id,journal,revision) VALUES(1,CAST(?1 AS TEXT),1)
         ON CONFLICT(id) DO UPDATE SET journal=excluded.journal, revision=library_state.revision+1",
        [catalog_rows::journal(state)?],
    )
    .map_err(io_error)?;
    Ok(())
}

#[cfg(feature = "test-support")]
fn upgrade_blob(db: &Connection) -> Result<()> {
    if let Some((raw, _)) = current(db)? {
        let state = suwop_core::v6::migrate(serde_json::from_str(&raw).map_err(invalid)?)?;
        db.execute(
            "UPDATE library_state SET journal=CAST(?1 AS TEXT) WHERE id=1",
            [catalog_rows::journal(&state)?],
        )
        .map_err(io_error)?;
        catalog_rows::write(db, &state)?;
        catalog_assets::write(db, &state, true)?;
        super::presence::detach_confirmed_removed(db, &state)?;
    }
    Ok(())
}

#[cfg(feature = "test-support")]
fn write_projection(
    db: &Connection,
    mut projection: catalog_assets::Projection<'_>,
) -> Result<(Vec<String>, Vec<String>)> {
    let mut removed = Vec::new();
    {
        let mut select = db.prepare("SELECT id FROM assets").map_err(io_error)?;
        let mut rows = select.query([]).map_err(io_error)?;
        while let Some(row) = rows.next().map_err(io_error)? {
            let id = row
                .get_ref(0)
                .map_err(io_error)?
                .as_str()
                .map_err(invalid)?;
            if !projection.ids.contains(id) {
                removed.push(id.to_owned());
            }
        }
    }
    if !removed.is_empty() {
        let mut delete = db
            .prepare("DELETE FROM assets WHERE id=?1")
            .map_err(io_error)?;
        for id in &removed {
            delete.execute([id]).map_err(io_error)?;
        }
    }
    let mut changed = Vec::new();
    if !projection.upserts.is_empty() {
        projection
            .upserts
            .sort_unstable_by_key(|(position, ..)| *position);
        let mut upsert = db.prepare(
            "INSERT INTO assets VALUES(?1,?2,CAST(?3 AS TEXT)) ON CONFLICT(id) DO UPDATE SET
             revision=excluded.revision,json=excluded.json WHERE assets.revision!=excluded.revision OR assets.json!=excluded.json"
        ).map_err(io_error)?;
        for (_, id, revision, json) in projection.upserts {
            if upsert
                .execute(params![id, revision, json])
                .map_err(io_error)?
                != 0
            {
                changed.push(id);
            }
        }
    }
    Ok((changed, removed))
}
