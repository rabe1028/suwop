use crate::{ReadTx, Result, ScopeId, WriteTx};
use rusqlite::params;
use serde::{Serialize, de::DeserializeOwned};
impl WriteTx<'_> {
    pub fn clear_trash(&mut self, scope: ScopeId) -> Result<()> {
        self.db
            .execute("DELETE FROM trash_item WHERE scope_id=?", [scope.0])?;
        Ok(())
    }
    pub fn put_trash<T: Serialize>(
        &mut self,
        scope: ScopeId,
        id: &str,
        ordinal: i64,
        body: &T,
    ) -> Result<()> {
        self.db
            .prepare_cached(
                "INSERT INTO trash_item VALUES(?, ?, ?, ?) ON CONFLICT(scope_id, native_id)
             DO UPDATE SET ordinal=excluded.ordinal, body=excluded.body",
            )?
            .execute(params![scope.0, id, ordinal, serde_json::to_string(body)?])?;
        Ok(())
    }
}
impl ReadTx<'_> {
    pub fn trash_page<T: DeserializeOwned>(&self, scope: ScopeId, offset: i64) -> Result<Vec<T>> {
        self.db
            .prepare_cached(
                "SELECT body FROM trash_item WHERE scope_id=? AND ordinal>=?
             ORDER BY ordinal LIMIT 512",
            )?
            .query_map(params![scope.0, offset], |r| r.get::<_, String>(0))?
            .map(|r| Ok(serde_json::from_str(&r?)?))
            .collect()
    }
}

impl ReadTx<'_> {
    pub fn trash_item<T: DeserializeOwned>(&self, key: &crate::model::AssetKey) -> Result<T> {
        let body:String=self.db.query_row("SELECT t.body FROM trash_item t JOIN scope s ON s.id=t.scope_id WHERE s.provider=? AND s.name=? AND t.native_id=?",params![key.provider as u8,key.scope,key.asset_id],|r|r.get(0))?;
        Ok(serde_json::from_str(&body)?)
    }
}
impl WriteTx<'_> {
    pub fn remove_trash(&mut self, scope: ScopeId, id: &str) -> Result<()> {
        self.db.execute(
            "DELETE FROM trash_item WHERE scope_id=? AND native_id=?",
            params![scope.0, id],
        )?;
        Ok(())
    }
    pub fn append_trash<T: Serialize>(&mut self, scope: ScopeId, id: &str, body: &T) -> Result<()> {
        let ordinal = self.db.query_row(
            "SELECT coalesce(max(ordinal),-1)+1 FROM trash_item WHERE scope_id=?",
            [scope.0],
            |r| r.get(0),
        )?;
        self.put_trash(scope, id, ordinal, body)
    }
}
