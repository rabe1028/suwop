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
