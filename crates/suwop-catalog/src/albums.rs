use crate::{ReadTx, Result, ScopeId, WriteTx, model::ScanAccess};
use rusqlite::params;
use serde::{Serialize, de::DeserializeOwned};
impl WriteTx<'_> {
    pub fn put_album_scope<T: Serialize>(
        &mut self,
        scope: ScopeId,
        access: ScanAccess,
        collections: &T,
    ) -> Result<()> {
        self.changes.album_writes += 1;
        self.db.execute(
            "INSERT OR REPLACE INTO album_scope VALUES(?,?,?)",
            params![scope.0, access as i64, serde_json::to_string(collections)?],
        )?;
        self.db
            .execute("DELETE FROM album WHERE scope_id=?", [scope.0])?;
        Ok(())
    }
    pub fn put_album<T: Serialize>(
        &mut self,
        scope: ScopeId,
        id: &str,
        ordinal: i64,
        title: &str,
        body: &T,
    ) -> Result<i64> {
        self.changes.album_writes += 1;
        self.db.execute(
            "INSERT OR REPLACE INTO album(scope_id, native_id, ordinal, title, body)
             VALUES(?, ?, ?, ?, ?)",
            params![scope.0, id, ordinal, title, serde_json::to_string(body)?],
        )?;
        Ok(self.db.last_insert_rowid())
    }
    pub fn put_members(&mut self, album: i64, offset: i64, ids: &[String]) -> Result<()> {
        self.changes.album_writes += 1;
        for (index, id) in ids.iter().enumerate() {
            self.db
                .prepare_cached("INSERT OR REPLACE INTO album_member VALUES(?,?,?)")?
                .execute(params![
                    album,
                    offset
                        .checked_add(i64::try_from(index).map_err(|_| crate::StoreError::Invalid)?)
                        .ok_or(crate::StoreError::Invalid)?,
                    id
                ])?;
        }
        Ok(())
    }
}
impl ReadTx<'_> {
    pub fn album<T: DeserializeOwned>(&self, scope: ScopeId, id: &str) -> Result<T> {
        Ok(serde_json::from_str(&self.db.query_row(
            "SELECT body FROM album WHERE scope_id=? AND native_id=?",
            params![scope.0, id],
            |r| r.get::<_, String>(0),
        )?)?)
    }
    pub fn album_contains(&self, album: i64, asset: &str) -> Result<bool> {
        Ok(self
            .db
            .prepare_cached(
                "SELECT EXISTS(SELECT 1 FROM album_member WHERE album_id=? AND native_id=?)",
            )?
            .query_row(params![album, asset], |row| row.get(0))?)
    }
    pub fn members(&self, album: i64, offset: i64) -> Result<Vec<String>> {
        Ok(self
            .db
            .prepare(
                "SELECT native_id FROM album_member
             WHERE album_id=? AND ordinal>=? ORDER BY ordinal LIMIT 512",
            )?
            .query_map(params![album, offset], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }
}
impl ReadTx<'_> {
    pub fn album_scope<T: DeserializeOwned>(&self, scope: ScopeId) -> Result<(ScanAccess, T)> {
        let (access, body) = self.db.query_row(
            "SELECT access,collections FROM album_scope WHERE scope_id=?",
            [scope.0],
            |r| Ok((r.get::<_, u8>(0)?, r.get::<_, String>(1)?)),
        )?;
        let access = match access {
            0 => ScanAccess::Full,
            1 => ScanAccess::Limited,
            2 => ScanAccess::Unavailable,
            _ => return Err(crate::StoreError::Invalid),
        };
        Ok((access, serde_json::from_str(&body)?))
    }
}

impl ReadTx<'_> {
    pub fn collection_level<T: DeserializeOwned>(
        &self,
        provider: crate::model::Provider,
        scope: &str,
        parent: Option<&str>,
        after: Option<i64>,
        limit: u32,
    ) -> Result<Vec<(i64, T)>> {
        let mut statement = self.db.prepare_cached(
            "SELECT c.key, json_remove(c.value,'$.children')
             FROM scope s JOIN album_scope t ON t.scope_id=s.id, json_each(t.collections) c
             WHERE s.provider=? AND s.name=? AND json_extract(c.value,'$.parent.albumID') IS ?
             AND c.key>? ORDER BY c.key LIMIT ?",
        )?;
        let mut rows = statement.query(params![
            provider as u8,
            scope,
            parent,
            after.unwrap_or(-1),
            limit.min(200)
        ])?;
        let mut result = Vec::new();
        while let Some(row) = rows.next()? {
            result.push((
                row.get(0)?,
                serde_json::from_str(&row.get::<_, String>(1)?)?,
            ));
        }
        Ok(result)
    }

    pub fn visible_album_members(
        &self,
        album: i64,
        after: Option<i64>,
        limit: u32,
        photo_id: Option<i64>,
    ) -> Result<Vec<(i64, String)>> {
        let limit = limit.min(512);
        let keys = self
            .db
            .prepare_cached(
                "SELECT m.ordinal,m.native_id FROM album_member m JOIN album b ON b.id=m.album_id
             JOIN asset a ON a.scope_id=b.scope_id AND a.native_id=m.native_id
             WHERE m.album_id=? AND m.ordinal>? AND a.eligible AND a.photo_id IS NOT NULL AND (?3 IS NULL OR a.photo_id=?3)
             ORDER BY m.ordinal LIMIT ?4",
            )?
            .query_map(params![album, after.unwrap_or(-1), photo_id, if photo_id.is_some() {limit + 1} else {limit}], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if keys.len() > limit as usize {
            return Err(crate::StoreError::Invalid);
        }
        Ok(keys)
    }
}

impl WriteTx<'_> {
    pub fn invalidate_albums(
        &mut self,
        provider: crate::model::Provider,
        name: Option<&str>,
    ) -> Result<()> {
        self.changes.album_writes += 1;
        self.db.execute("UPDATE album_scope SET access=? WHERE scope_id IN (SELECT id FROM scope WHERE provider=? AND (?3 IS NULL OR name=?3))",params![ScanAccess::Unavailable as u8,provider as u8,name])?;
        Ok(())
    }
}

impl ReadTx<'_> {
    pub fn album_scope_id(&self, provider: crate::model::Provider, name: &str) -> Result<ScopeId> {
        Ok(ScopeId(self.db.query_row(
            "SELECT id FROM scope WHERE provider=? AND name=?",
            params![provider as u8, name],
            |r| r.get(0),
        )?))
    }
}
