use crate::{ReadTx, Result, ScopeId, WriteTx, model::ScanAccess};
use rusqlite::params;
use serde::{Serialize, de::DeserializeOwned};
impl WriteTx<'_> {
    /// Reconcile a complete validated snapshot. A `PhotoKit` resource download
    /// can signal a collection change without changing any memberships.
    pub fn refresh_albums<'a, T: Serialize, P: Serialize + 'a>(
        &mut self,
        scope: ScopeId,
        access: ScanAccess,
        collections: &T,
        albums: impl Iterator<Item = (&'a str, &'a str, &'a P, &'a [crate::model::AssetKey])>,
    ) -> Result<()> {
        self.changes.album_writes += 1;
        self.db.execute(
            "INSERT OR REPLACE INTO album_scope VALUES(?,?,?)",
            params![scope.0, access as i64, serde_json::to_string(collections)?],
        )?;
        let mut retained = Vec::new();
        for (ordinal, (key, title, permissions, members)) in albums.enumerate() {
            let ordinal = i64::try_from(ordinal).map_err(|_| crate::StoreError::Invalid)?;
            let id = self.db.query_row(
                "INSERT INTO album(scope_id,native_id,ordinal,title,title_key,body) VALUES(?,?,?,?,?,?)
                 ON CONFLICT(scope_id,native_id) DO UPDATE SET ordinal=excluded.ordinal,
                    title=excluded.title, title_key=excluded.title_key,
                    body=excluded.body RETURNING id",
                params![
                    scope.0,
                    key,
                    ordinal,
                    title,
                    title.to_lowercase(),
                    serde_json::to_string(permissions)?
                ],
                |row| row.get::<_, i64>(0),
            )?;
            retained.push(id);
            if !self.read().same_members(id, members)? {
                self.db
                    .execute("DELETE FROM album_member WHERE album_id=?", [id])?;
                for (index, batch) in members.chunks(512).enumerate() {
                    let ids = batch.iter().map(|k| k.asset_id.clone()).collect::<Vec<_>>();
                    let offset =
                        i64::try_from(index * 512).map_err(|_| crate::StoreError::Invalid)?;
                    self.put_members(id, offset, &ids)?;
                }
            }
        }
        self.db.execute(
            "DELETE FROM album WHERE scope_id=? AND id NOT IN (SELECT value FROM json_each(?))",
            params![scope.0, serde_json::to_string(&retained)?],
        )?;
        self.db.execute(
            "UPDATE album SET kind=json_extract(c.value,'$.kind')
             FROM album_scope t, json_each(t.collections) c WHERE t.scope_id=?1
             AND album.scope_id=?1 AND album.native_id=
                 CASE c.type WHEN 'object' THEN json_extract(c.value,'$.key.albumID') END",
            [scope.0],
        )?;
        Ok(())
    }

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
            "INSERT OR REPLACE INTO album(scope_id, native_id, ordinal, title, title_key, body)
             VALUES(?, ?, ?, ?, ?, ?)",
            params![
                scope.0,
                id,
                ordinal,
                title,
                title.to_lowercase(),
                serde_json::to_string(body)?
            ],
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
    fn same_members(&self, album: i64, members: &[crate::model::AssetKey]) -> Result<bool> {
        let mut stmt = self.db.prepare_cached(
            "SELECT ordinal,native_id FROM album_member WHERE album_id=? ORDER BY ordinal",
        )?;
        let mut rows = stmt.query([album])?;
        for (index, key) in (0_i64..).zip(members) {
            let Some(row) = rows.next()? else {
                return Ok(false);
            };
            if row.get::<_, i64>(0)? != index
                || row.get_ref(1)? != rusqlite::types::ValueRef::Text(key.asset_id.as_bytes())
            {
                return Ok(false);
            }
        }
        Ok(rows.next()?.is_none())
    }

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
            .query_map(params![album, after.unwrap_or(-1), photo_id, limit], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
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
