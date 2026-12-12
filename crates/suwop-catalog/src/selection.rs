use crate::{AssetPk, PhotoId, Result, WriteTx};

impl WriteTx<'_> {
    pub fn set_apple_gate(&mut self, open: bool) -> Result<()> {
        self.apple_ok = open;
        self.changes.scopes_changed = true;
        if !open {
            self.db.execute(
                "DELETE FROM selection
             WHERE asset_pk IN ( SELECT b.pk
             FROM selection x
             JOIN asset a ON a.pk=x.asset_pk
             JOIN scope s ON s.id=a.scope_id
             JOIN asset b ON b.photo_id=a.photo_id
             WHERE s.provider=0)",
                [],
            )?;
        }
        Ok(())
    }
    pub fn select(&mut self, pk: AssetPk) -> Result<()> {
        self.db
            .prepare_cached("INSERT OR IGNORE INTO selection VALUES(?)")?
            .execute([pk.0])?;
        self.dirty.touched.insert(pk.0);
        Ok(())
    }
    pub(crate) fn reconcile(&self, id: PhotoId) -> Result<()> {
        self.db
            .prepare_cached(
                "DELETE FROM selection
             WHERE asset_pk IN (SELECT pk
             FROM asset
             WHERE photo_id=?1)
             AND EXISTS(SELECT 1
             FROM asset a
             JOIN scope s ON s.id=a.scope_id LEFT
             JOIN selection x ON x.asset_pk=a.pk
             WHERE a.photo_id=?1
             AND (x.asset_pk IS NULL OR NOT a.eligible OR a.operate_blocks<>0 OR
                 a.duplicate_in_scan OR (s.provider=0
             AND NOT ?2)))",
            )?
            .execute(rusqlite::params![id.0, self.apple_ok])?;
        Ok(())
    }
}
