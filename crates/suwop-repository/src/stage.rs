use crate::{Catalog, CommitError, ReadTx, Result, StoreError};
use rusqlite::{OptionalExtension, params};
use suwop_domain::transfer_lifecycle::{ReceiptChange, receipt_change};

pub type RowRev = i64;
type Attempt = [u8; 16];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Table {
    Receipt,
    Journal(i64),
}
#[derive(Debug)]
struct StageKey {
    table: Table,
    id: String,
    phase: i64,
    rev: RowRev,
    attempt: Attempt,
}

impl ReadTx<'_> {
    fn stage_landed(&self, k: &StageKey) -> Result<bool> {
        let row: Option<(i64, i64, Option<Attempt>)> = match k.table {
            Table::Receipt => self
                .db
                .query_row(
                    "SELECT phase,rev,attempt_id FROM receipt WHERE id=?",
                    [&k.id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?,
            Table::Journal(f) => self
                .db
                .query_row(
                    "SELECT phase,rev,attempt_id FROM journal WHERE family=? AND id=?",
                    params![f, k.id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?,
        };
        Ok(row.is_some_and(|(phase, rev, attempt)| {
            phase == k.phase && rev == k.rev && attempt == Some(k.attempt)
        }))
    }
}

#[derive(Debug)]
pub struct DurableStage {
    key: StageKey,
    body: String,
}
#[derive(Debug)]
pub enum JournalChange<'a, R> {
    Stage(&'a R, Option<RowRev>),
    Result(&'a R, Option<RowRev>),
    Remove(&'a R, RowRev),
}
impl Catalog {
    pub fn persist_batch<R: JournalRecord>(
        &self,
        changes: &[JournalChange<'_, R>],
    ) -> std::result::Result<Vec<DurableStage>, CommitError> {
        let family = R::FAMILY as i64;
        #[cfg(any(test, feature = "test-support"))]
        for change in changes {
            let phase = match *change {
                JournalChange::Stage(r, _) | JournalChange::Result(r, _) => r.phase(),
                JournalChange::Remove(..) => crate::journal::REMOVED,
            };
            crate::fixture::journal_attempt(self, family, phase)?;
        }
        let mut pending = Vec::with_capacity(changes.len());
        let mut ids = std::collections::BTreeSet::new();
        let result = self
            .write(|tx| {
                for change in changes {
                    let row = match *change {
                        JournalChange::Stage(r, _)
                        | JournalChange::Result(r, _)
                        | JournalChange::Remove(r, _) => r,
                    };
                    let id = row.id().into_owned();
                    if !ids.insert(id.clone()) {
                        return Err(StoreError::Invalid);
                    }
                    let attempt = tx.attempt()?;
                    let (rev, phase, body) = match *change {
                        JournalChange::Stage(r, e) => (
                            tx.save_journal(r, e, attempt, true)?,
                            r.phase(),
                            serde_json::to_string(r)?,
                        ),
                        JournalChange::Result(r, e) => (
                            tx.save_journal(r, e, attempt, false)?,
                            r.phase(),
                            String::new(),
                        ),
                        JournalChange::Remove(_, e) => (
                            tx.remove_journal::<R>(&id, e, attempt)?,
                            crate::journal::REMOVED,
                            String::new(),
                        ),
                    };
                    pending.push((
                        StageKey {
                            table: Table::Journal(family),
                            id,
                            phase,
                            rev,
                            attempt,
                        },
                        body,
                    ));
                }
                Ok(())
            })
            .map(|_| ());
        self.settle(pending, result)
    }
    fn settle(
        &self,
        pending: Vec<(StageKey, String)>,
        result: std::result::Result<(), CommitError>,
    ) -> std::result::Result<Vec<DurableStage>, CommitError> {
        match result {
            Ok(()) => {}
            Err(e @ CommitError::Rejected(_)) => return Err(e),
            Err(CommitError::Unknown(_)) => {
                if !self
                    .read(|tx| {
                        for (key, _) in &pending {
                            if !tx.stage_landed(key)? {
                                return Ok(false);
                            }
                        }
                        Ok(!pending.is_empty())
                    })
                    .map_err(CommitError::Unknown)?
                {
                    return Err(CommitError::Rejected(StoreError::Stale));
                }
            }
        }
        #[cfg(any(test, feature = "test-support"))]
        for (key, _) in &pending {
            if key.table == Table::Receipt {
                crate::fixture::receipt_committed(key.phase);
            }
            if let Table::Journal(f) = key.table {
                crate::fixture::journal_committed(self, f, key.phase);
                if crate::fixture::unsettled(self, f) {
                    return Err(CommitError::Unknown(StoreError::Storage));
                }
            }
        }
        Ok(pending
            .into_iter()
            .map(|(key, body)| DurableStage { key, body })
            .collect())
    }
}
use crate::{WriteTx, journal::JournalRecord, model::TransferReceipt};
impl WriteTx<'_> {
    pub(crate) fn attempt(&self) -> Result<Attempt> {
        Ok(self
            .db
            .prepare_cached("SELECT randomblob(16)")?
            .query_row([], |r| r.get(0))?)
    }
}
impl DurableStage {
    #[must_use]
    pub fn revision(&self) -> RowRev {
        self.key.rev
    }
    pub fn authorize<R: JournalRecord>(self, expected: &R) -> Result<()> {
        self.check(
            Table::Journal(R::FAMILY as i64),
            &expected.id(),
            expected.phase(),
            &serde_json::to_string(expected)?,
        )
    }
    pub fn check_deletion(&self, tx: &ReadTx<'_>, r: &TransferReceipt) -> Result<()> {
        use crate::{fences::FenceKind, model::TransferPhase};
        if r.phase != TransferPhase::DeletingSource || !tx.stage_landed(&self.key)? {
            return Err(StoreError::Stale);
        }
        tx.check_receipt_trash(r)?;
        for a in &r.source {
            if !tx.can_present(&a.key, true)?
                || !matches!(
                    tx.fences(std::slice::from_ref(&a.key))?.as_slice(),
                    [(_, FenceKind::DeletingSource)]
                )
            {
                return Err(StoreError::Invalid);
            }
        }
        for a in &r.destination {
            if !tx.can_operate(&a.key, true)?
                || !tx.fences(std::slice::from_ref(&a.key))?.is_empty()
            {
                return Err(StoreError::Invalid);
            }
        }
        Ok(())
    }
    pub fn authorize_receipt(self, expected: &TransferReceipt) -> Result<()> {
        self.check(
            Table::Receipt,
            &expected.id,
            expected.phase as i64,
            &serde_json::to_string(expected)?,
        )
    }
    fn check(self, table: Table, id: &str, phase: i64, body: &str) -> Result<()> {
        if self.key.table == table
            && self.key.id == id
            && self.key.phase == phase
            && self.body == body
        {
            Ok(())
        } else {
            Err(StoreError::Invalid)
        }
    }
}
impl Catalog {
    fn persist(
        &self,
        table: Table,
        id: String,
        phase: i64,
        body: String,
        apply: impl FnOnce(&mut WriteTx<'_>, Attempt) -> Result<RowRev>,
    ) -> std::result::Result<DurableStage, CommitError> {
        #[cfg(any(test, feature = "test-support"))]
        if let Table::Journal(f) = table {
            crate::fixture::journal_attempt(self, f, phase)?;
        }
        let mut key = None;
        let result = self
            .write(|tx| {
                let attempt = tx.attempt()?;
                let rev = apply(tx, attempt)?;
                key = Some(StageKey {
                    table,
                    id,
                    phase,
                    rev,
                    attempt,
                });
                Ok(())
            })
            .map(|_| ());
        let Some(key) = key else {
            return Err(result
                .err()
                .unwrap_or(CommitError::Rejected(StoreError::Invalid)));
        };
        self.settle(vec![(key, body)], result)?
            .pop()
            .ok_or(CommitError::Rejected(StoreError::Invalid))
    }
    pub fn persist_stage<R: JournalRecord>(
        &self,
        r: &R,
        expected: Option<RowRev>,
    ) -> std::result::Result<DurableStage, CommitError> {
        self.persist(
            Table::Journal(R::FAMILY as i64),
            r.id().into_owned(),
            r.phase(),
            serde_json::to_string(r).map_err(StoreError::from)?,
            |tx, a| tx.save_journal(r, expected, a, true),
        )
    }
    pub fn persist_result<R: JournalRecord>(
        &self,
        record: &R,
        expected: Option<RowRev>,
    ) -> std::result::Result<RowRev, CommitError> {
        self.persist_result_with_assets::<R>(record, expected, &[])
    }
    pub fn persist_result_with_assets<R: JournalRecord>(
        &self,
        record: &R,
        expected: Option<RowRev>,
        assets: &[crate::model::StoredAsset],
    ) -> std::result::Result<RowRev, CommitError> {
        self.persist_result_with(record, expected, assets, |_| Ok(()))
    }
    /// `apply` commits with the record, or neither does.
    pub fn persist_result_with<R: JournalRecord>(
        &self,
        record: &R,
        expected: Option<RowRev>,
        assets: &[crate::model::StoredAsset],
        apply: impl FnOnce(&mut WriteTx<'_>) -> Result<()>,
    ) -> std::result::Result<RowRev, CommitError> {
        self.persist(
            Table::Journal(R::FAMILY as i64),
            record.id().into_owned(),
            record.phase(),
            String::new(),
            |tx, attempt| {
                let rev = tx.save_journal(record, expected, attempt, false)?;
                if let Some(first) = assets.first() {
                    let scope = tx.scope(first.key.provider, &first.key.scope)?;
                    tx.upsert_assets(scope, assets, crate::Upsert::Verified)?;
                }
                apply(tx)?;
                Ok(rev)
            },
        )
        .map(|stage| stage.revision())
    }
    pub fn persist_removal<R: JournalRecord>(
        &self,
        id: &str,
        expected: RowRev,
    ) -> std::result::Result<RowRev, CommitError> {
        self.persist_removal_with_assets::<R>(id, expected, &[])
    }
    pub fn persist_removal_with_assets<R: JournalRecord>(
        &self,
        id: &str,
        expected: RowRev,
        assets: &[crate::model::StoredAsset],
    ) -> std::result::Result<RowRev, CommitError> {
        self.persist_removal_with::<R>(id, expected, |tx| {
            if let Some(first) = assets.first() {
                let scope = tx.scope(first.key.provider, &first.key.scope)?;
                tx.upsert_assets(scope, assets, crate::Upsert::Verified)?;
            }
            Ok(())
        })
    }
    pub fn persist_removal_with<R: JournalRecord>(
        &self,
        id: &str,
        expected: RowRev,
        apply: impl FnOnce(&mut WriteTx<'_>) -> Result<()>,
    ) -> std::result::Result<RowRev, CommitError> {
        self.persist(
            Table::Journal(R::FAMILY as i64),
            id.into(),
            crate::journal::REMOVED,
            String::new(),
            |tx, attempt| {
                let rev = tx.remove_journal::<R>(id, expected, attempt)?;
                apply(tx)?;
                Ok(rev)
            },
        )
        .map(|stage| stage.revision())
    }
    pub fn persist_promotion<I: JournalRecord, P: crate::journal::Promotion<I>>(
        &self,
        intent: &I,
        expected: RowRev,
        pending: &P,
    ) -> std::result::Result<RowRev, CommitError> {
        use crate::journal::JournalFamily;
        self.persist(
            Table::Journal(P::FAMILY as i64),
            pending.id().into_owned(),
            pending.phase(),
            String::new(),
            |tx, attempt| {
                if !pending.matches_intent(intent)
                    || I::FAMILY != JournalFamily::UploadIntent
                    || P::FAMILY != JournalFamily::PendingUpload
                {
                    return Err(StoreError::Invalid);
                }
                let old = tx
                    .read()
                    .journal::<I>(&intent.id())?
                    .ok_or(StoreError::Stale)?;
                if serde_json::to_value(old.value)? != serde_json::to_value(intent)? {
                    return Err(StoreError::Stale);
                }
                tx.delete_journal::<I>(&intent.id(), expected)?;
                tx.save_journal(pending, None, attempt, false)
            },
        )
        .map(|stage| stage.revision())
    }
    pub fn persist_receipt_result(
        &self,
        r: &TransferReceipt,
        expected: RowRev,
    ) -> std::result::Result<RowRev, CommitError> {
        use crate::model::TransferPhase::Copied;
        if r.phase.announces_native_write() {
            return Err(StoreError::Invalid.into());
        }
        self.persist(
            Table::Receipt,
            r.id.clone(),
            r.phase as i64,
            String::new(),
            |tx, a| {
                let rev = tx.save_receipt(r, Some(expected), Some(a))?;
                if r.phase == Copied {
                    for group in [&r.source, &r.destination] {
                        let key = &group.first().ok_or(StoreError::Invalid)?.key;
                        let scope = tx.scope(key.provider, &key.scope)?;
                        tx.upsert_assets(scope, group, crate::Upsert::Verified)?;
                    }
                }
                Ok(rev)
            },
        )
        .map(|s| s.revision())
    }
    pub fn cancel_deletion(
        &self,
        stage: DurableStage,
        r: &TransferReceipt,
    ) -> std::result::Result<RowRev, CommitError> {
        use crate::model::TransferPhase::{Copied, DeletingSource};
        if r.phase != Copied {
            return Err(StoreError::Invalid.into());
        }
        let mut deleting = r.clone();
        deleting.phase = DeletingSource;
        self.persist(
            Table::Receipt,
            r.id.clone(),
            r.phase as i64,
            String::new(),
            |tx, a| {
                if !tx.read().stage_landed(&stage.key)? {
                    return Err(StoreError::Stale);
                }
                let rev = stage.revision().checked_add(1).ok_or(StoreError::Invalid)?;
                let prior = tx.read().receipt(&r.id)?.ok_or(StoreError::Stale)?;
                if receipt_change(Some(&prior.value), r) != Some(ReceiptChange::DeletionCancelled) {
                    return Err(StoreError::Invalid);
                }
                stage.authorize_receipt(&deleting)?;
                tx.store_receipt(r, rev, a)?;
                Ok(rev)
            },
        )
        .map(|s| s.revision())
    }
    pub fn persist_receipt(
        &self,
        r: &TransferReceipt,
        expected: Option<RowRev>,
    ) -> std::result::Result<DurableStage, CommitError> {
        if !r.phase.announces_native_write() {
            return Err(StoreError::Invalid.into());
        }
        self.persist(
            Table::Receipt,
            r.id.clone(),
            r.phase as i64,
            serde_json::to_string(r).map_err(StoreError::from)?,
            |tx, a| tx.save_receipt(r, expected, Some(a)),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn another_attempt_at_the_same_phase_and_revision_never_authorizes()
    -> std::result::Result<(), CommitError> {
        let c = Catalog::open_temp()?;
        c.write(|tx| {
            tx.db.execute(
                "INSERT INTO journal VALUES(1,'id',1,0,1,?,'{}',NULL,NULL)",
                [[1u8; 16]],
            )?;
            Ok(())
        })?;
        let key = StageKey {
            table: Table::Journal(1),
            id: "id".into(),
            phase: 0,
            rev: 1,
            attempt: [2; 16],
        };
        assert!(
            c.settle(
                vec![(key, "{}".into())],
                Err(CommitError::Unknown(StoreError::Storage))
            )
            .is_err()
        );
        Ok(())
    }
}
