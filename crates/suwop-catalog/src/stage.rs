use crate::{Catalog, CommitError, ReadTx, Result, StoreError};
use rusqlite::{OptionalExtension, params};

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
impl Catalog {
    fn settle(
        &self,
        key: StageKey,
        body: String,
        result: std::result::Result<(), CommitError>,
    ) -> std::result::Result<DurableStage, CommitError> {
        match result {
            Ok(()) => {}
            Err(e @ CommitError::Rejected(_)) => return Err(e),
            Err(CommitError::Unknown(_)) => {
                if !self
                    .read(|tx| tx.stage_landed(&key))
                    .map_err(CommitError::Unknown)?
                {
                    return Err(CommitError::Rejected(StoreError::Stale));
                }
            }
        }
        Ok(DurableStage { key, body })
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
        self.settle(key, body, result)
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
        self.persist(
            Table::Journal(R::FAMILY as i64),
            record.id().into_owned(),
            record.phase(),
            String::new(),
            |tx, attempt| tx.save_journal(record, expected, attempt, false),
        )
        .map(|stage| stage.revision())
    }
    pub fn persist_removal<R: JournalRecord>(
        &self,
        id: &str,
        expected: RowRev,
    ) -> std::result::Result<RowRev, CommitError> {
        self.persist(
            Table::Journal(R::FAMILY as i64),
            id.into(),
            crate::journal::REMOVED,
            String::new(),
            |tx, attempt| tx.remove_journal::<R>(id, expected, attempt),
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
    pub fn persist_receipt(
        &self,
        r: &TransferReceipt,
        expected: Option<RowRev>,
    ) -> std::result::Result<DurableStage, CommitError> {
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
                key,
                "{}".into(),
                Err(CommitError::Unknown(StoreError::Storage))
            )
            .is_err()
        );
        Ok(())
    }
}
