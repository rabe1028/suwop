use crate::analysis_store::{Result, error};
use rusqlite::Connection;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
pub const UNSUPPORTED_CATALOG_VERSION: &str = "Unsupported local catalog version";

#[derive(Debug)]
pub struct Store {
    pub(crate) root: PathBuf,
    pub(crate) db: Connection,
    pub(crate) catalog: Option<std::sync::Arc<crate::Catalog>>,
}
impl Store {
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn open(root: &Path) -> Result<Self> {
        let catalog = crate::Catalog::open(root).map_err(|e| match e {
            crate::StoreError::UnsupportedCatalogVersion => UNSUPPORTED_CATALOG_VERSION,
            _ => "Local catalog could not be opened",
        })?;
        let mut store = Self::open_existing(root)?;
        store.catalog = Some(catalog);
        Ok(store)
    }
    pub(crate) fn open_existing(root: &Path) -> Result<Self> {
        let root = root.canonicalize().map_err(error)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700))
                .map_err(error)?;
        }
        let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE;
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
        if version == crate::CATALOG_EPOCH {
            db.execute_batch("PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON; PRAGMA cache_size=-2048; PRAGMA secure_delete=FAST;
            CREATE TEMP VIEW assets AS SELECT analysis_id AS id, revision FROM asset WHERE analysis_id IS NOT NULL;").map_err(error)?;
            return Ok(Self {
                root,
                db,
                catalog: None,
            });
        }
        Err(UNSUPPORTED_CATALOG_VERSION.into())
    }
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
#[cfg(test)]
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
}
