use crate::{Catalog, Result, StoreError, WriteTx, assets, fences::FenceKind, model::AssetKey};
use rusqlite::params;
use suwop_domain::transfer_lifecycle;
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
    // Epoch 9 originally wrote only operation-to-operation references.
    // Backfill once, transactionally, without invalidating pending operations.
    fn index_existing_subjects(&self) -> Result<()> {
        use crate::journal::{JournalFamily, RefKind};
        if self.read().kv::<bool>("journal.subjects.v1")?.is_some() {
            return Ok(());
        }
        let mut query = self.db.prepare(
            "SELECT j.family,j.id,k.value FROM journal j,json_each(j.body,'$.keys') k WHERE family=? AND phase>=0
             UNION ALL SELECT j.family,j.id,json_extract(t.value,'$.key') FROM journal j,json_each(j.body,'$.targets') t WHERE family=? AND phase>=0"
        )?;
        let mut rows = query.query(params![
            JournalFamily::Metadata as i64,
            JournalFamily::AppleVisibility as i64
        ])?;
        let mut put = self
            .db
            .prepare("INSERT OR IGNORE INTO journal_ref VALUES(?,?,?,?)")?;
        while let Some(row) = rows.next()? {
            let key: AssetKey = serde_json::from_str(&row.get::<_, String>(2)?)?;
            put.execute(params![
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                RefKind::Asset as i64,
                serde_json::to_string(&key)?
            ])?;
        }
        self.db.execute(
            "INSERT INTO kv(key,body) VALUES('journal.subjects.v1','true')",
            [],
        )?;
        Ok(())
    }
    fn recover(&mut self) -> Result<()> {
        self.index_existing_subjects()?;
        self.apple_ok = false;
        self.fresh_apple_scan = false;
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
            let saved = self.read().receipt(&id)?.ok_or(StoreError::Invalid)?;
            let step = transfer_lifecycle::recover(&saved.value).ok_or(StoreError::Invalid)?;
            self.put_receipt(&step.receipt, Some(saved.rev))?;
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
