use crate::{Result, StoreError};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Serialize, de::DeserializeOwned};
use std::sync::Mutex;

#[derive(Debug, Default)]
pub struct Rows {
    connection: Mutex<Option<Connection>>,
}

impl Rows {
    fn with<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let mut slot = self.connection.lock().map_err(|_| StoreError::Storage)?;
        if slot.is_none() {
            let db = Connection::open("")?;
            db.execute_batch("PRAGMA cache_size=-256; CREATE TABLE item(id TEXT UNIQUE NOT NULL, body BLOB NOT NULL)")?;
            *slot = Some(db);
        }
        f(slot.as_ref().ok_or(StoreError::Storage)?)
    }
    pub fn put(&self, id: &str, value: &impl Serialize) -> Result<()> {
        self.with(|db| {
            db.execute(
                "INSERT OR REPLACE INTO item VALUES(?,?)",
                params![id, serde_json::to_vec(value)?],
            )?;
            Ok(())
        })
    }
    pub fn get<T: DeserializeOwned>(&self, id: &str) -> Result<Option<T>> {
        self.with(|db| {
            db.query_row("SELECT body FROM item WHERE id=?", [id], |r| {
                r.get::<_, Vec<u8>>(0)
            })
            .optional()?
            .map(|b| serde_json::from_slice(&b).map_err(Into::into))
            .transpose()
        })
    }
    pub fn page<T: DeserializeOwned>(&self, after: i64) -> Result<Vec<(i64, T)>> {
        self.with(|db| {
            db.prepare_cached("SELECT rowid,body FROM item WHERE rowid>? ORDER BY rowid LIMIT 128")?
                .query_map([after], |r| Ok((r.get(0)?, r.get::<_, Vec<u8>>(1)?)))?
                .map(|row| {
                    let (id, b) = row?;
                    Ok((id, serde_json::from_slice(&b)?))
                })
                .collect()
        })
    }
    pub fn remove(&self, id: &str) -> Result<()> {
        self.with(|db| {
            db.execute("DELETE FROM item WHERE id=?", [id])?;
            Ok(())
        })
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    pub fn len(&self) -> usize {
        self.with(|db| {
            usize::try_from(db.query_row("SELECT count(*) FROM item", [], |r| r.get::<_, i64>(0))?)
                .map_err(|_| StoreError::Invalid)
        })
        .unwrap_or(usize::MAX)
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn contains(&self, id: &str) -> bool {
        self.with(|db| {
            Ok(
                db.query_row("SELECT EXISTS(SELECT 1 FROM item WHERE id=?)", [id], |r| {
                    r.get(0)
                })?,
            )
        })
        .unwrap_or(true)
    }
    pub fn insert(&self, id: String) -> bool {
        self.with(|db| Ok(db.execute("INSERT OR IGNORE INTO item VALUES(?,X'')", [id])? == 1))
            .unwrap_or(false)
    }
}
