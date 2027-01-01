use crate::{
    ReadTx, Result, StoreError, WriteTx, assets,
    fences::{Fence, FenceKind},
    journal::{Versioned, decode, revision},
    model::{AssetKey, TransferReceipt},
    stage::RowRev,
};
use rusqlite::{OptionalExtension, params};
use std::collections::BTreeSet;
use suwop_domain::{
    protection::PendingTrash,
    transfer_lifecycle::{ReceiptChange, receipt_change},
};
impl ReadTx<'_> {
    pub fn receipt(&self, id: &str) -> Result<Option<Versioned<TransferReceipt>>> {
        self.db
            .prepare_cached("SELECT rev,body FROM receipt WHERE id=?")?
            .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .map(decode)
            .transpose()
    }
    pub fn receipts_touching(&self, keys: &[AssetKey]) -> Result<Vec<TransferReceipt>> {
        let mut ids = BTreeSet::new();
        let mut stmt = self.db.prepare_cached(
            "SELECT receipt_id FROM receipt_member
             WHERE provider=? AND scope=? AND native_id=?",
        )?;
        for k in keys {
            for id in stmt.query_map(params![k.provider as i64, k.scope, k.asset_id], |r| {
                r.get::<_, String>(0)
            })? {
                ids.insert(id?);
            }
        }
        ids.into_iter()
            .map(|id| Ok(self.receipt(&id)?.ok_or(StoreError::Invalid)?.value))
            .collect()
    }
    pub fn check_transfer_trash(
        &self,
        group: &[crate::model::StoredAsset],
        target: Option<(crate::model::Provider, &str)>,
    ) -> Result<()> {
        for asset in group {
            if self
                .fences(std::slice::from_ref(&asset.key))?
                .iter()
                .any(|(_, k)| *k == FenceKind::TrashPending)
            {
                return Err(StoreError::Invalid);
            }
        }
        let mut stmt = self.db.prepare_cached(
            "SELECT provider, scope, CAST(witness AS TEXT)
             FROM fence INDEXED BY fence_owner
             WHERE kind=? AND witness IS NOT NULL",
        )?;
        let rows = stmt.query_map([FenceKind::TrashPending as i64], |r| {
            Ok((
                assets::provider(r.get(0)?)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (provider, scope, witness) = row?;
            let trash = PendingTrash {
                provider,
                scope: &scope,
                checksums: &witness,
            };
            if group.iter().any(|a| trash.blocks_transfer_of(a, target)) {
                return Err(StoreError::Invalid);
            }
        }
        Ok(())
    }
    pub(crate) fn check_receipt_trash(&self, r: &TransferReceipt) -> Result<()> {
        self.check_transfer_trash(
            &r.source,
            Some((r.destination_provider, &r.destination_scope)),
        )?;
        self.check_transfer_trash(&r.destination, None)
    }
}
impl WriteTx<'_> {
    pub fn put_receipt(&mut self, r: &TransferReceipt, expected: Option<RowRev>) -> Result<RowRev> {
        self.save_receipt(r, expected, None)
    }
    pub(crate) fn save_receipt(
        &mut self,
        r: &TransferReceipt,
        expected: Option<RowRev>,
        permit: Option<[u8; 16]>,
    ) -> Result<RowRev> {
        let old = self.read().receipt(&r.id)?;
        let rev = revision(old.as_ref().map(|v| v.rev), expected)?;
        let prior = old.as_ref().map(|v| &v.value);
        match receipt_change(prior, r).ok_or(StoreError::Invalid)? {
            ReceiptChange::CopyStarted if permit.is_some() => self.check_copy_start(r)?,
            ReceiptChange::DeletionAuthorized => self.check_deletion_start(r)?,
            ReceiptChange::DeletionCancelled => return Err(StoreError::Invalid),
            ReceiptChange::CopyStarted
            | ReceiptChange::CopyVerified
            | ReceiptChange::DeletionSettled => {}
        }
        let attempt = match permit {
            Some(id) => id,
            None => self.attempt()?,
        };
        self.store_receipt(r, rev, attempt)?;
        Ok(rev)
    }
    fn check_copy_start(&self, r: &TransferReceipt) -> Result<()> {
        let read = self.read();
        read.check_receipt_trash(r)?;
        for asset in &r.source {
            let held = read.fences(std::slice::from_ref(&asset.key))?;
            if held
                .iter()
                .any(|(_, kind)| kind.blocks_transfer_from(r.intent))
            {
                return Err(StoreError::Invalid);
            }
        }
        Ok(())
    }
    fn check_deletion_start(&self, r: &TransferReceipt) -> Result<()> {
        let read = self.read();
        read.check_receipt_trash(r)?;
        for asset in r.source.iter().chain(&r.destination) {
            let key = &asset.key;
            if !read.can_operate(key, self.apple_ok)?
                || !read.fences(std::slice::from_ref(key))?.is_empty()
            {
                return Err(StoreError::Invalid);
            }
        }
        Ok(())
    }
    pub(crate) fn store_receipt(
        &mut self,
        r: &TransferReceipt,
        rev: RowRev,
        attempt: [u8; 16],
    ) -> Result<()> {
        self.dirty.receipt_members(self.db, &r.id)?;
        self.db
            .execute("DELETE FROM receipt_member WHERE receipt_id=?", [&r.id])?;
        self.db
            .prepare_cached(
                "INSERT INTO receipt VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT(id) DO
             UPDATE
             SET phase=excluded.phase, rev=excluded.rev, attempt_id=excluded.attempt_id,
             body=excluded.body",
            )?
            .execute(params![
                r.id,
                r.created_at,
                r.phase as i64,
                r.intent as i64,
                r.destination_provider as i64,
                r.destination_scope,
                rev,
                attempt,
                serde_json::to_string(r)?
            ])?;
        for (side, group) in [(0, &r.source), (1, &r.destination)] {
            for a in group {
                let hashes: Vec<u8> = a
                    .checksums()
                    .iter()
                    .filter_map(|s| assets::checksum(Some(s)))
                    .flatten()
                    .collect();
                self.db
                    .prepare_cached("INSERT INTO receipt_member VALUES(?,?,?,?,?,?)")?
                    .execute(params![
                        r.id,
                        side,
                        a.key.provider as i64,
                        a.key.scope,
                        a.key.asset_id,
                        hashes
                    ])?;
            }
        }
        self.dirty.receipt_members(self.db, &r.id)?;
        let kind = FenceKind::on_transfer_source(r.phase);
        let fences = kind.map_or_else(Vec::new, |k| {
            r.source.iter().map(|a| Fence::new(k, &a.key)).collect()
        });
        self.replace_fences(&format!("r:{}", r.id), &fences)
    }
}
