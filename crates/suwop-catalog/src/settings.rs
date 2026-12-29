use crate::{
    ReadTx, Result, StoreError, WriteTx,
    journal::{Versioned, decode, revision},
    stage::RowRev,
};
use rusqlite::{OptionalExtension, params};
use serde::{Serialize, de::DeserializeOwned};

#[derive(Debug)]
pub struct ConnectionRow {
    pub kind: i64,
    pub id: String,
    pub body: String,
}
pub trait Roster: Sized {
    fn rows(&self) -> Result<Vec<ConnectionRow>>;
    fn from_rows(rows: Vec<ConnectionRow>) -> Result<Self>;
    fn validate(&self) -> Result<()>;
}
impl ReadTx<'_> {
    pub fn kv<T: DeserializeOwned>(&self, key: &str) -> Result<Option<Versioned<T>>> {
        self.db
            .query_row("SELECT rev,body FROM kv WHERE key=?", [key], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?
            .map(decode)
            .transpose()
    }
    pub fn connections<R: Roster>(&self) -> Result<R> {
        R::from_rows(
            self.db
                .prepare("SELECT kind,id,body FROM connection ORDER BY ordinal")?
                .query_map([], |r| {
                    Ok(ConnectionRow {
                        kind: r.get(0)?,
                        id: r.get(1)?,
                        body: r.get(2)?,
                    })
                })?
                .collect::<rusqlite::Result<_>>()?,
        )
    }
}
impl WriteTx<'_> {
    pub fn put_kv<T: Serialize>(
        &mut self,
        key: &str,
        value: &T,
        expected: Option<RowRev>,
    ) -> Result<RowRev> {
        let old = self.read().kv::<serde_json::Value>(key)?;
        let rev = revision(old.as_ref().map(|v| v.rev), expected)?;
        let body = serde_json::to_string(value)?;
        if key == "apple.scope" {
            let scope: String = serde_json::from_str(&body)?;
            if scope.is_empty() || old.is_some_and(|v| v.value != scope) {
                return Err(StoreError::Invalid);
            }
        }
        self.db.execute(
            "INSERT OR REPLACE INTO kv VALUES(?,?,?)",
            params![key, rev, body],
        )?;
        Ok(rev)
    }
    pub fn put_connections<R: Roster>(&mut self, roster: &R) -> Result<()> {
        roster.validate()?;
        self.db.execute("DELETE FROM connection", [])?;
        for (i, row) in roster.rows()?.into_iter().enumerate() {
            self.db.execute(
                "INSERT INTO connection VALUES(?,?,?,?)",
                params![
                    row.kind,
                    row.id,
                    i64::try_from(i).map_err(|_| StoreError::Invalid)?,
                    row.body
                ],
            )?;
        }
        self.read().connections::<R>()?.validate()
    }
}

impl WriteTx<'_> {
    pub fn forget_inventory(&mut self, provider: crate::model::Provider, name: &str) -> Result<()> {
        let Some(scope) = self
            .db
            .query_row(
                "SELECT id FROM scope WHERE provider=? AND name=?",
                params![provider as u8, name],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
        else {
            return Ok(());
        };
        loop {
            let keys = self
                .db
                .prepare_cached("SELECT pk FROM asset WHERE scope_id=? LIMIT 512")?
                .query_map([scope], |r| r.get::<_, i64>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if keys.is_empty() {
                break;
            }
            for pk in keys {
                self.remove(pk)?;
            }
        }
        self.detach_forgotten(scope)?;
        self.db.execute("DELETE FROM scope WHERE id=?", [scope])?;
        self.db.execute(
            "DELETE FROM facet WHERE NOT EXISTS(SELECT 1 FROM asset_facet WHERE facet_id=facet.id)",
            [],
        )?;
        self.changes.scopes_changed = true;
        Ok(())
    }
}
