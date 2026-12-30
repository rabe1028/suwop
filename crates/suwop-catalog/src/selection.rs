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
             CROSS JOIN asset a ON a.pk=x.asset_pk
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
use crate::{
    ReadTx, StoreError,
    browse::{Browse, Seek},
};
use std::collections::HashSet;
impl ReadTx<'_> {
    // Drive these aggregates from the usually empty selection. SQLite
    // otherwise scans every asset even for a single favorite toggle.
    pub fn selected_providers(&self, open: bool) -> Result<Vec<crate::model::Provider>> {
        self.db.prepare_cached("SELECT DISTINCT s.provider FROM selection x CROSS JOIN asset a ON a.pk=x.asset_pk JOIN scope s ON s.id=a.scope_id WHERE a.eligible AND a.operate_blocks=0 AND (? OR s.provider<>0)")?
            .query_map([open], |row| crate::assets::provider(row.get(0)?))?.collect::<rusqlite::Result<_>>().map_err(Into::into)
    }

    pub fn selection_counts(&self, open: bool) -> Result<(u32, u32)> {
        Ok(self.db.query_row("SELECT count(DISTINCT a.photo_id),count(*) FROM selection x CROSS JOIN asset a ON a.pk=x.asset_pk JOIN scope s ON s.id=a.scope_id WHERE a.eligible AND a.operate_blocks=0 AND (? OR s.provider<>0)",[open],|r|Ok((r.get(0)?,r.get(1)?)))?)
    }
}
impl WriteTx<'_> {
    pub fn clear_selection(&mut self) -> Result<()> {
        if self.db.execute("DELETE FROM selection", [])? != 0 {
            self.changes.selection_writes += 1;
        }
        Ok(())
    }
    pub fn select_photos(&mut self, ids: &[i64], selected: bool) -> Result<()> {
        if ids.len() > 512 {
            return Err(StoreError::Invalid);
        }
        for &id in ids {
            if selected {
                self.add_selection(id)?;
            } else {
                self.drop_selection(id)?;
            }
            self.changes.selection_writes += 1;
        }
        Ok(())
    }
    fn drop_selection(&self, id: i64) -> Result<()> {
        self.db
            .prepare_cached(
                "DELETE FROM selection WHERE asset_pk IN (SELECT pk FROM asset WHERE photo_id=?)",
            )?
            .execute([id])?;
        Ok(())
    }
    fn add_selection(&self, id: i64) -> Result<()> {
        self.db.prepare_cached("INSERT OR IGNORE INTO selection SELECT a.pk FROM asset a WHERE a.photo_id=?1 AND NOT EXISTS(SELECT 1 FROM asset b JOIN scope s ON s.id=b.scope_id WHERE b.photo_id=?1 AND (NOT b.eligible OR b.operate_blocks<>0 OR b.duplicate_in_scan OR (s.provider=0 AND NOT ?2)))")?.execute(rusqlite::params![id,self.apple_ok])?;
        Ok(())
    }
    /// Drops what is selected but not part of the window.
    pub fn keep_selected_in(
        &mut self,
        make: impl for<'a> FnOnce(&'a ReadTx<'a>) -> Result<Browse<'a>>,
    ) -> Result<()> {
        let read = self.read();
        let mut hidden = read.selected_photos()?;
        if hidden.is_empty() {
            return Ok(());
        }
        make(&read)?.visit(None, true, |_, seek| {
            hidden.remove(&seek.id);
            !hidden.is_empty()
        })?;
        for &id in &hidden {
            self.drop_selection(id)?;
        }
        if !hidden.is_empty() {
            self.changes.selection_writes += 1;
        }
        Ok(())
    }
    pub fn select_window(
        &mut self,
        make: impl for<'a> FnOnce(&'a ReadTx<'a>) -> Result<Browse<'a>>,
        range: Option<(&Seek, &Seek)>,
    ) -> Result<()> {
        let read = self.read();
        let view = make(&read)?;
        let mut error = None;
        let mut started = false;
        let mut finished = false;

        view.visit(range.map(|v| v.0), true, |_, seek| {
            if let Some((from, to)) = range {
                if !started && (from.id, from.ordinal) != (seek.id, seek.ordinal) {
                    return false;
                }
                started = true;
                finished = (to.id, to.ordinal) == (seek.id, seek.ordinal);
            }
            if let Err(e) = self.add_selection(seek.id) {
                error = Some(e);
                return false;
            }
            !finished
        })?;
        if let Some(e) = error {
            return Err(e);
        }
        if range.is_some() && !finished {
            return Err(StoreError::Stale);
        }
        self.changes.selection_writes += 1;
        Ok(())
    }
}

impl ReadTx<'_> {
    pub fn selected(&self, id: i64) -> Result<bool> {
        Ok(self.db.prepare_cached("SELECT EXISTS(SELECT 1 FROM selection x JOIN asset a ON a.pk=x.asset_pk WHERE a.photo_id=?)")?.query_row([id],|r|r.get(0))?)
    }
    fn selected_photos(&self) -> Result<HashSet<i64>> {
        self.db
            .prepare_cached(
                "SELECT DISTINCT a.photo_id FROM selection x CROSS JOIN asset a ON a.pk=x.asset_pk",
            )?
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()
            .map_err(Into::into)
    }
    pub fn selected_page(&self, after: i64) -> Result<Vec<(i64, crate::model::AssetKey)>> {
        self.db.prepare_cached("SELECT a.pk,s.provider,s.name,a.native_id FROM selection x JOIN asset a ON a.pk=x.asset_pk JOIN scope s ON s.id=a.scope_id WHERE x.asset_pk>? ORDER BY x.asset_pk LIMIT 512")?.query_map([after],|r|Ok((r.get(0)?,crate::model::AssetKey{provider:crate::assets::provider(r.get(1)?)?,scope:r.get(2)?,asset_id:r.get(3)?})))?.collect::<rusqlite::Result<_>>().map_err(Into::into)
    }
    pub fn preview_keys(&self) -> Result<Vec<crate::model::AssetKey>> {
        self.db.prepare_cached("SELECT s.provider,s.name,a.native_id FROM preview_preference x JOIN asset a ON a.pk=x.asset_pk JOIN scope s ON s.id=a.scope_id")?.query_map([],|r|Ok(crate::model::AssetKey{provider:crate::assets::provider(r.get(0)?)?,scope:r.get(1)?,asset_id:r.get(2)?}))?.collect::<rusqlite::Result<_>>().map_err(Into::into)
    }
}
