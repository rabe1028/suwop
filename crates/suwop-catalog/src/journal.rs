use crate::{ReadTx, Result, StoreError, WriteTx, fences::Fence, stage::RowRev};
use rusqlite::{OptionalExtension, params};
use serde::{Serialize, de::DeserializeOwned};
use std::borrow::Cow;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JournalFamily {
    Import,
    Metadata,
    Live,
    Closure,
    Amazon = 5,
    ImmichVisibility,
    Protection,
    AppleVisibility,
    EditPaste,
    PendingUpload,
    UploadIntent,
    Trash,
    AppleTrash,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefKind {
    Discharge,
    Retire,
    Restore = 3,
    Asset = 4,
}
#[derive(Debug)]
pub struct Versioned<T> {
    pub value: T,
    pub rev: RowRev,
}
pub trait Promotion<I: JournalRecord>: JournalRecord {
    fn matches_intent(&self, intent: &I) -> bool;
}
pub trait JournalRecord: Serialize + DeserializeOwned {
    const FAMILY: JournalFamily;
    fn id(&self) -> Cow<'_, str>;
    fn phase(&self) -> i64;
    fn fences(&self) -> Vec<Fence> {
        vec![]
    }
    fn names(&self) -> Vec<String> {
        vec![]
    }
    fn subjects(&self) -> Vec<&crate::model::AssetKey> {
        vec![]
    }
    fn refs(&self) -> Vec<(RefKind, String)> {
        vec![]
    }
    fn validate(&self, _prior: Option<&Self>, _tx: &ReadTx<'_>) -> Result<()> {
        Ok(())
    }
    fn starts_attempt(&self, prior: Option<&Self>) -> bool {
        prior.is_none()
    }
    fn recovery(&self) -> Result<Option<Self>> {
        Ok(None)
    }
    fn changes_outcome(&self, _prior: &Self) -> bool {
        false
    }
}
#[derive(Debug, Default)]
pub(crate) struct LiveWrites {
    added: bool,
    outcomes: usize,
}
impl LiveWrites {
    pub(crate) fn validate(&self) -> Result<()> {
        if self.outcomes > 1 || self.added && self.outcomes != 0 {
            return Err(StoreError::Invalid);
        }
        Ok(())
    }
}
pub(crate) fn revision(old: Option<RowRev>, expected: Option<RowRev>) -> Result<RowRev> {
    if old != expected {
        return Err(StoreError::Stale);
    }
    old.unwrap_or_default()
        .checked_add(1)
        .ok_or(StoreError::Invalid)
}
pub(crate) fn decode<T: DeserializeOwned>((rev, body): (RowRev, String)) -> Result<Versioned<T>> {
    Ok(Versioned {
        rev,
        value: serde_json::from_str(&body)?,
    })
}
pub(crate) const RECOVERED: i64 = 1 << 32;
pub(crate) const REMOVED: i64 = -1;
impl ReadTx<'_> {
    pub fn journal<R: JournalRecord>(&self, id: &str) -> Result<Option<Versioned<R>>> {
        self.db
            .prepare_cached("SELECT rev,body FROM journal WHERE family=? AND id=? AND phase>=0")?
            .query_row(params![R::FAMILY as i64, id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?
            .map(decode)
            .transpose()
    }
    pub fn journal_page<R: JournalRecord>(
        &self,
        after: Option<i64>,
        limit: u32,
    ) -> Result<Vec<(i64, Versioned<R>)>> {
        self.db
            .prepare_cached(
                "SELECT ordinal, rev, body FROM journal
             WHERE family=? AND ordinal>? AND phase>=0
             ORDER BY ordinal LIMIT ?",
            )?
            .query_map(
                params![R::FAMILY as i64, after.unwrap_or_default(), limit.min(512)],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?
            .map(|row| {
                let (i, rev, body) = row?;
                Ok((i, decode((rev, body))?))
            })
            .collect()
    }
    pub fn journal_in_flight<R: JournalRecord>(&self) -> Result<Vec<Versioned<R>>> {
        self.db
            .prepare_cached(
                "SELECT rev, body FROM journal INDEXED BY journal_active
             WHERE family=? AND recovery_phase IS NOT NULL",
            )?
            .query_map([R::FAMILY as i64], |r| Ok((r.get(0)?, r.get(1)?)))?
            .map(|r| decode(r?))
            .collect()
    }
    pub fn live_revision(&self) -> Result<RowRev> {
        use JournalFamily::{Closure, ImmichVisibility, Live, Protection};
        Ok(self.db.query_row(
            "SELECT coalesce(sum(rev),0) FROM journal WHERE family IN (?,?,?,?)",
            params![
                Live as i64,
                Closure as i64,
                ImmichVisibility as i64,
                Protection as i64
            ],
            |r| r.get(0),
        )?)
    }
    /// Union by ordinal so a multi-asset operation is returned exactly once, oldest first.
    pub fn related<'a, R: JournalRecord>(
        &self,
        keys: impl IntoIterator<Item = &'a crate::model::AssetKey>,
    ) -> Result<Vec<Versioned<R>>> {
        let mut ids = std::collections::BTreeMap::new();
        let mut stmt = self.db.prepare_cached(
            "SELECT j.ordinal,j.id FROM journal_ref r INDEXED BY journal_ref_target
             CROSS JOIN journal j ON j.family=r.family AND j.id=r.id
             WHERE r.target=? AND r.kind=? AND r.family=? AND j.phase>=0",
        )?;
        for key in keys {
            let mut rows = stmt.query(params![
                serde_json::to_string(key)?,
                RefKind::Asset as i64,
                R::FAMILY as i64
            ])?;
            while let Some(row) = rows.next()? {
                ids.insert(row.get::<_, i64>(0)?, row.get::<_, String>(1)?);
            }
        }
        ids.values()
            .map(|id| self.journal(id)?.ok_or(StoreError::Invalid))
            .collect()
    }
    pub fn referenced(&self, kind: RefKind, id: &str) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM journal_ref WHERE target=? AND kind=?)",
            params![id, kind as i64],
            |r| r.get(0),
        )?)
    }
}
impl WriteTx<'_> {
    #[must_use]
    pub fn read(&self) -> ReadTx<'_> {
        ReadTx {
            db: self.db,
            fresh_apple_scan: false,
            open_scopes: None,
        }
    }
    pub(crate) fn index_subjects<R: JournalRecord>(&self, record: &R) -> Result<()> {
        let mut stmt = self
            .db
            .prepare_cached("INSERT OR IGNORE INTO journal_ref VALUES(?,?,?,?)")?;
        for key in record.subjects() {
            stmt.execute(params![
                R::FAMILY as i64,
                record.id(),
                RefKind::Asset as i64,
                serde_json::to_string(key)?
            ])?;
        }
        Ok(())
    }
    /// Only the verified revision may transition its own session hold. Other
    /// owners, duplicate-scan, visibility and protection fences stay in force.
    pub fn begin_metadata_readback(
        &mut self,
        id: &str,
        rev: RowRev,
        keys: &[crate::model::AssetKey],
    ) -> Result<()> {
        use crate::fences::FenceKind;
        let owner = self.metadata_owner(id, rev)?;
        if keys.is_empty() {
            return Err(StoreError::Invalid);
        }
        let mut change=self.db.prepare_cached(
            "UPDATE fence SET kind=? WHERE owner=? AND kind=? AND session=1 AND provider=? AND scope=? AND native_id=?")?;
        for k in keys {
            if change.execute(params![
                FenceKind::MetadataInFlight as i64,
                owner,
                FenceKind::MetadataIntentHold as i64,
                k.provider as i64,
                k.scope,
                k.asset_id
            ])? != 1
            {
                return Err(StoreError::Stale);
            }
        }
        drop(change);
        for k in keys {
            self.recount_key(k)?;
        }
        Ok(())
    }
    pub fn release_metadata_hold(&mut self, id: &str, rev: RowRev) -> Result<()> {
        let owner = self.metadata_owner(id, rev)?;
        self.replace_fences(&owner, &[])
    }
    fn metadata_owner(&self, id: &str, rev: RowRev) -> Result<String> {
        let family = JournalFamily::Metadata as i64;
        let current: bool = self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM journal WHERE family=? AND id=? AND rev=? AND phase>=0)",
            params![family, id, rev],
            |r| r.get(0),
        )?;
        if !current {
            return Err(StoreError::Stale);
        }
        Ok(format!("j{family}:{id}"))
    }
    pub fn put_journal<R: JournalRecord>(
        &mut self,
        r: &R,
        expected: Option<RowRev>,
    ) -> Result<RowRev> {
        self.save_journal(r, expected, self.attempt()?, false)
    }
    pub(crate) fn save_journal<R: JournalRecord>(
        &mut self,
        r: &R,
        expected: Option<RowRev>,
        attempt: [u8; 16],
        native: bool,
    ) -> Result<RowRev> {
        let family = R::FAMILY;
        let f = family as i64;
        let id = r.id();
        if id.is_empty() || !(0..RECOVERED).contains(&r.phase()) {
            return Err(StoreError::Invalid);
        }
        let old = self.read().journal::<R>(&id)?;
        let mut rev = revision(old.as_ref().map(|o| o.rev), expected)?;
        if old.is_none()
            && let Some(last) = self
                .db
                .query_row(
                    "SELECT rev FROM journal WHERE family=? AND id=? AND phase=-1",
                    params![f, id],
                    |row| row.get::<_, i64>(0),
                )
                .optional()?
        {
            rev = revision(Some(last), Some(last))?;
        }
        let prior = old.as_ref().map(|o| &o.value);
        r.validate(prior, &self.read())?;
        let starts = r.starts_attempt(prior);
        if native && !starts {
            return Err(StoreError::Invalid);
        }
        match (family, prior) {
            (JournalFamily::Live, Some(p)) => {
                self.live.outcomes += usize::from(r.changes_outcome(p));
            }
            (JournalFamily::Live | JournalFamily::Closure, None) => self.live.added = true,
            (JournalFamily::Closure, Some(_)) => {
                return Err(StoreError::Invalid);
            }
            _ => {}
        }
        self.live.validate()?;
        let recovery = r.recovery()?;
        let next = recovery
            .as_ref()
            .map(JournalRecord::phase)
            .or_else(|| starts.then(|| RECOVERED + r.phase()));
        let body = serde_json::to_string(r)?;

        self.db
            .prepare_cached(
                "INSERT INTO journal(family, id, ordinal, phase, rev, attempt_id, body,
             recovery_phase, recovery_body) VALUES(?1, ?2,(SELECT
             ifnull(max(ordinal),0)+1 FROM journal
             WHERE family=?1), ?3, ?4, ?5, ?6, ?7, ?8) ON CONFLICT(family, id) DO UPDATE
             SET phase=excluded.phase, rev=excluded.rev, attempt_id=excluded.attempt_id,
             body=excluded.body, recovery_phase=excluded.recovery_phase,
             recovery_body=excluded.recovery_body",
            )?
            .execute(params![
                f,
                id,
                r.phase(),
                rev,
                attempt,
                body,
                next,
                recovery.map(|v| serde_json::to_string(&v)).transpose()?
            ])?;
        self.db.execute(
            "DELETE FROM journal_name WHERE family=? AND id=?",
            params![f, id],
        )?;
        self.db.execute(
            "DELETE FROM journal_ref WHERE family=? AND id=?",
            params![f, id],
        )?;
        for name in r.names() {
            self.db
                .execute(
                    "INSERT INTO journal_name VALUES(?,?,?)",
                    params![name.to_ascii_lowercase(), f, id],
                )
                .map_err(|_| StoreError::Invalid)?;
        }
        self.index_subjects(r)?;
        for (kind, target) in r.refs() {
            if !self.db.query_row(
                "SELECT EXISTS(SELECT 1 FROM journal_name WHERE name=?)",
                [target.to_ascii_lowercase()],
                |row| row.get::<_, bool>(0),
            )? {
                return Err(StoreError::Invalid);
            }
            self.db
                .execute(
                    "INSERT INTO journal_ref VALUES(?,?,?,?)",
                    params![f, id, kind as i64, target],
                )
                .map_err(|_| StoreError::Invalid)?;
        }
        self.replace_fences(&format!("j{f}:{id}"), &r.fences())?;
        Ok(rev)
    }
    pub fn delete_journal<R: JournalRecord>(&mut self, id: &str, expected: RowRev) -> Result<()> {
        self.remove_journal::<R>(id, expected, self.attempt()?)
            .map(|_| ())
    }
    pub(crate) fn remove_journal<R: JournalRecord>(
        &mut self,
        id: &str,
        expected: RowRev,
        attempt: [u8; 16],
    ) -> Result<RowRev> {
        use JournalFamily::{
            Amazon, AppleTrash, EditPaste, PendingUpload, Protection, Trash, UploadIntent,
        };
        if !matches!(
            R::FAMILY,
            Amazon | AppleTrash | EditPaste | PendingUpload | Protection | Trash | UploadIntent
        ) {
            return Err(StoreError::Invalid);
        }
        let f = R::FAMILY as i64;
        if self.db.execute(
            "UPDATE journal
             SET phase=?, rev=rev+1, body='null', attempt_id=?, recovery_phase=NULL,
             recovery_body=NULL WHERE family=? AND id=? AND rev=? AND phase>=0",
            params![REMOVED, attempt, f, id, expected],
        )? != 1
        {
            return Err(StoreError::Stale);
        }
        self.replace_fences(&format!("j{f}:{id}"), &[])?;
        revision(Some(expected), Some(expected))
    }
}
