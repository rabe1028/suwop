use crate::{
    Catalog, Result, StoreError, WriteTx, assets,
    fences::FenceKind,
    model::{AssetKey, TransferPhase},
};
impl Catalog {
    pub fn recover_open(&self) -> Result<()> {
        self.write(|tx| {
            tx.recover()?;
            Ok(())
        })
        .map(|_| ())
        .map_err(|_| StoreError::Storage)
    }
}
impl WriteTx<'_> {
    fn recover(&mut self) -> Result<()> {
        self.apple_ok = false;
        self.db.execute_batch(
            "DELETE FROM full_access; DELETE FROM active_scan; DELETE
             FROM scan_seen; DELETE FROM selection;",
        )?;
        let pks = self
            .db
            .prepare(
                "SELECT asset_pk FROM preview_preference UNION SELECT asset_pk
             FROM presentation_grant",
            )?
            .query_map([], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        self.db
            .execute_batch("DELETE FROM presentation_grant; DELETE FROM preview_preference;")?;
        for pk in pks {
            self.touch_old(pk)?;
            self.refresh_eligibility(pk)?;
        }
        let keys = self
            .db
            .prepare(
                "SELECT provider, scope, native_id FROM fence WHERE session=1
             UNION SELECT provider, scope, native_id
             FROM fence INDEXED BY fence_owner WHERE kind=? AND satisfied=1",
            )?
            .query_map([FenceKind::ImmichVisibility as i64], |r| {
                Ok(AssetKey {
                    provider: assets::provider(r.get(0)?)?,
                    scope: r.get(1)?,
                    asset_id: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        self.db.execute("DELETE FROM fence WHERE session=1", [])?;
        self.db.execute(
            "UPDATE fence SET satisfied=0 WHERE kind=? AND satisfied=1",
            [FenceKind::ImmichVisibility as i64],
        )?;
        for key in keys {
            self.recount_key(&key)?;
        }
        let ids = self
            .db
            .prepare(
                "SELECT id FROM receipt INDEXED BY receipt_open
             WHERE phase IN (0,2,4) AND phase=2",
            )?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for id in ids {
            let mut r = self.read().receipt(&id)?.ok_or(StoreError::Invalid)?;
            r.value.phase = TransferPhase::DeletionUncertain;
            self.put_receipt(&r.value, Some(r.rev))?;
        }
        self.db.execute(
            "UPDATE journal INDEXED BY journal_active
             SET phase=recovery_phase, body=coalesce(recovery_body, body),
             recovery_phase=NULL, recovery_body=NULL, rev=rev+1
             WHERE recovery_phase IS NOT NULL",
            [],
        )?;
        Ok(())
    }
}
