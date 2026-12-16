use crate::{Result, StoreError};
use rusqlite::Connection;
use std::{fs, path::Path};
// Analysis identifiers changed encoding without changing the SQLite DDL.
pub const CATALOG_EPOCH: i64 = 10;
pub(crate) fn open(path: &Path) -> Result<Connection> {
    if path.exists() {
        let db = Connection::open(path)?;
        let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
        match version.cmp(&CATALOG_EPOCH) {
            std::cmp::Ordering::Greater => return Err(StoreError::UnsupportedCatalogVersion),
            std::cmp::Ordering::Equal => return Ok(db),
            std::cmp::Ordering::Less => {}
        }
        drop(db);
        for suffix in ["-wal", "-shm", ""] {
            let mut file = path.as_os_str().to_owned();
            file.push(suffix);
            if let Err(e) = fs::remove_file(file)
                && e.kind() != std::io::ErrorKind::NotFound
            {
                return Err(e.into());
            }
        }
    }
    let mut db = Connection::open(path)?;
    db.pragma_update(None, "page_size", 2048)?;
    db.pragma_update(None, "auto_vacuum", "INCREMENTAL")?;
    let tx = db.transaction()?;
    tx.execute_batch(include_str!("schema.sql"))?;
    tx.pragma_update(None, "user_version", CATALOG_EPOCH)?;
    tx.commit()?;
    Ok(db)
}
#[test]
fn schema_matches_epoch() {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(include_bytes!("schema.sql"));
    assert_eq!(
        include_str!("../schema.lock")
            .lines()
            .next_back()
            .unwrap_or_default(),
        format!("{CATALOG_EPOCH} {hash:x}")
    );
}
