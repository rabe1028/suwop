use crate::{
    ReadTx, Result, StoreError, WriteTx, assets,
    fences::{Fence, FenceKind},
    journal::{Versioned, decode, revision},
    model::{AssetKey, TransferPhase, TransferReceipt},
    stage::RowRev,
};
use rusqlite::{OptionalExtension, params};
use std::collections::BTreeMap;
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
        let mut rows = BTreeMap::new();
        let mut stmt = self.db.prepare_cached(
            "SELECT r.id, r.body FROM receipt_member m
             JOIN receipt r ON r.id=m.receipt_id
             WHERE m.provider=? AND m.scope=? AND m.native_id=?",
        )?;
        for k in keys {
            for row in stmt.query_map(params![k.provider as i64, k.scope, k.asset_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })? {
                let (id, body) = row?;
                rows.insert(id, serde_json::from_str(&body)?);
            }
        }
        Ok(rows.into_values().collect())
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
            let destination = target == Some((provider, scope.as_str()));
            for asset in group {
                if provider == crate::model::Provider::Apple
                    || destination
                    || (asset.key.provider == provider && asset.key.scope == scope)
                {
                    let hashes = asset.checksums();
                    if witness.split(',').any(|hash| hashes.contains(hash)) {
                        return Err(StoreError::Invalid);
                    }
                }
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
        use TransferPhase::{Copied, Copying, DeletingSource, DeletionUncertain, Moved};
        let old = self.read().receipt(&r.id)?;
        let rev = revision(old.as_ref().map(|v| v.rev), expected)?;
        if r.id.is_empty()
            || r.source.is_empty()
            || r.signatures.is_empty()
            || r.signatures.iter().any(|s| !s.valid())
        {
            return Err(StoreError::Invalid);
        }
        match (old.map(|v| v.value), r.phase) {
            (None, Copying) if r.destination.is_empty() => {
                if permit.is_some() {
                    self.read().check_receipt_trash(r)?;
                    for asset in &r.source {
                        for (_, kind) in self.read().fences(std::slice::from_ref(&asset.key))? {
                            if r.intent != crate::model::TransferIntent::Copy
                                || !matches!(
                                    kind,
                                    FenceKind::UncertainSource | FenceKind::DeletingSource
                                )
                            {
                                return Err(StoreError::Invalid);
                            }
                        }
                    }
                }
            }
            (Some(mut prior), phase) => {
                match (prior.phase, phase) {
                    (Copying, Copied)
                        if !r.destination.is_empty()
                            && r.destination.iter().all(|a| {
                                a.key.provider == r.destination_provider
                                    && a.key.scope == r.destination_scope
                            }) =>
                    {
                        prior.destination.clone_from(&r.destination);
                    }
                    (Copied, DeletingSource)
                        if prior.move_blockers().is_empty() && !prior.destination.is_empty() =>
                    {
                        self.read().check_receipt_trash(r)?;
                        for asset in r.source.iter().chain(&r.destination) {
                            let key = &asset.key;
                            if !self.read().can_operate(key, self.apple_ok)?
                                || !self.read().fences(std::slice::from_ref(key))?.is_empty()
                            {
                                return Err(StoreError::Invalid);
                            }
                        }
                    }
                    (DeletingSource, Moved | DeletionUncertain) => {}
                    _ => return Err(StoreError::Invalid),
                }
                prior.phase = phase;
                if &prior != r {
                    return Err(StoreError::Invalid);
                }
            }
            _ => return Err(StoreError::Invalid),
        }
        let attempt = match permit {
            Some(id) => id,
            None => self.attempt()?,
        };
        self.store_receipt(r, rev, attempt)?;
        Ok(rev)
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
        let kind = match r.phase {
            TransferPhase::DeletingSource => Some(FenceKind::DeletingSource),
            TransferPhase::DeletionUncertain => Some(FenceKind::UncertainSource),
            _ => None,
        };
        let fences = kind.map_or_else(Vec::new, |k| {
            r.source.iter().map(|a| Fence::new(k, &a.key)).collect()
        });
        self.replace_fences(&format!("r:{}", r.id), &fences)
    }
}
