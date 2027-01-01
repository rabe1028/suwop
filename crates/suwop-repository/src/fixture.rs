#[cfg(test)]
pub(crate) use crate::pool::Temp;
use crate::{
    AssetPk, Catalog, ReadTx, Result, StoreError, Upsert, WriteTx, assets,
    materialize::{Inventory, Photo, zone},
    model::{AssetKey, LibrarySnapshot, TransferReceipt},
};
use rusqlite::params;
use std::sync::Arc;

#[must_use]
#[derive(Debug, Default)]
pub struct CatalogFixture {
    snapshots: Vec<LibrarySnapshot>,
    receipts: Vec<TransferReceipt>,
}
impl CatalogFixture {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn snapshot(mut self, s: LibrarySnapshot) -> Self {
        self.snapshots.push(s);
        self
    }
    pub fn receipt(mut self, r: TransferReceipt) -> Self {
        self.receipts.push(r);
        self
    }
    pub fn build(self) -> std::result::Result<Arc<Catalog>, crate::CommitError> {
        let c = Catalog::open_temp()?;
        c.write(|tx| {
            for s in self.snapshots {
                tx.fixture_snapshot(&s)?;
            }
            for r in &self.receipts {
                tx.fixture_receipt(r)?;
            }
            Ok(())
        })?;
        Ok(c)
    }
}
impl WriteTx<'_> {
    pub fn fixture_snapshot(&mut self, s: &LibrarySnapshot) -> Result<()> {
        let scope = self.scope(s.provider, &s.scope)?;
        self.db.execute(
            "UPDATE scope SET access=?,scanned_at=? WHERE id=?",
            params![s.access as i64, s.scanned_at, scope.0],
        )?;
        self.upsert_assets(scope, &s.assets, Upsert::Verified)?;
        self.set_full_access(scope, s.access == crate::model::ScanAccess::Full)?;
        Ok(())
    }
    pub fn fixture_receipt(&mut self, r: &TransferReceipt) -> Result<()> {
        self.store_receipt(r, 1, self.attempt()?)
    }
    pub fn fixture_block(&mut self, key: &AssetKey, hard: bool, operate: bool) -> Result<()> {
        use crate::fences::{Fence, FenceKind};
        let kind = if hard {
            FenceKind::AppProtected
        } else {
            FenceKind::TrashPending
        };
        let fences = if hard || operate {
            vec![Fence::new(kind, key)]
        } else {
            vec![]
        };
        self.replace_fences(&format!("fixture:{}", key.id()), &fences)
    }
}
impl ReadTx<'_> {
    pub fn fixture_assets(&self, scope: crate::ScopeId) -> Result<Vec<crate::model::StoredAsset>> {
        self.db
            .prepare_cached("SELECT pk FROM asset WHERE scope_id=? ORDER BY pk LIMIT 512")?
            .query_map([scope.0], |row| row.get::<_, i64>(0))?
            .map(|pk| assets::load(self.db, pk?))
            .collect()
    }

    pub fn asset_pk(&self, key: &AssetKey) -> Result<AssetPk> {
        assets::lookup(self.db, key)?
            .map(AssetPk)
            .ok_or(StoreError::Invalid)
    }
    pub fn integrity_check(&self) -> Result<bool> {
        Ok(self
            .db
            .query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))?
            == "ok")
    }
    pub fn matches_rebuild(&self) -> Result<bool> {
        let mut all = Inventory::default();
        for pk in self
            .db
            .prepare_cached("SELECT pk FROM asset WHERE eligible")?
            .query_map([], |r| r.get::<_, i64>(0))?
        {
            all.add(self.db, pk?)?;
        }
        for body in self
            .db
            .prepare_cached("SELECT body FROM receipt")?
            .query_map([], |r| r.get::<_, String>(0))?
        {
            all.receipts.push(serde_json::from_str(&body?)?);
        }
        for (pk, _, facts) in all.keys.values() {
            if !crate::facets::matches(self.db, *pk, &facts.facets())? {
                return Ok(false);
            }
        }
        let stray: bool = self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM facet WHERE NOT EXISTS(
                 SELECT 1 FROM asset_facet WHERE facet_id=facet.id))
             OR EXISTS(SELECT 1 FROM asset_facet x JOIN asset a ON a.pk=x.asset_pk
                 WHERE NOT a.eligible)",
            [],
            |r| r.get(0),
        )?;
        Ok(!stray && self.matches(all.rows(zone(self.db)?))?)
    }
    pub(crate) fn matches(&self, mut expected: Vec<Photo>) -> Result<bool> {
        if self
            .db
            .prepare_cached(
                "SELECT EXISTS(SELECT 1
             FROM asset
             WHERE eligible<>(photo_id IS NOT NULL) OR (photo_id IS NOT NULL
             AND NOT EXISTS(SELECT 1
             FROM photo
             WHERE id=asset.photo_id)))",
            )?
            .query_row([], |r| r.get::<_, bool>(0))?
        {
            return Ok(false);
        }
        expected.sort_unstable_by_key(|p| p.id);
        let mut stmt = self.db.prepare_cached(
            "SELECT p.*, t.text, t.ungated_text, t.contents, t.ungated_contents
             FROM photo p LEFT
             JOIN photo_text t ON t.photo_id=p.id ORDER BY p.id",
        )?;
        let mut rows = stmt.query([])?;
        let mut members = self
            .db
            .prepare_cached("SELECT pk FROM asset WHERE photo_id=? ORDER BY pk")?;
        for p in expected {
            let Some(r) = rows.next()? else {
                return Ok(false);
            };
            let actual = Photo {
                id: r.get(0)?,
                members: members
                    .query_map([p.id], |r| r.get(0))?
                    .collect::<rusqlite::Result<_>>()?,
                ungated: r.get::<_, isize>(2)?.cast_unsigned(),
                mask: r.get(3)?,
                class: r.get(4)?,
                preview: r.get(5)?,
                sort: r.get(6)?,
                day: r.get(7)?,
                name: r.get(8)?,
                flags: r.get(9)?,
                ungated_flags: r.get(10)?,
                playback: r.get(11)?,
                added: r.get(12)?,
                ungated_added: r.get(13)?,
                text: r.get(14)?,
                ungated_text: r.get(15)?,
                contents: r.get(16)?,
                ungated_contents: r.get(17)?,
            };
            if p != actual || p.members.len().cast_signed() != r.get::<_, isize>(1)? {
                return Ok(false);
            }
        }
        Ok(rows.next()?.is_none())
    }
}

#[derive(Debug, Clone, Copy)]
pub enum UnknownCommit {
    Missing,
    OtherAttempt,
    Landed,
}
impl ReadTx<'_> {
    pub fn active_count(&self) -> Result<i64> {
        Ok(self.db.query_row(
            "SELECT count(*) FROM journal WHERE recovery_phase IS NOT NULL",
            [],
            |r| r.get(0),
        )?)
    }
    pub fn recovered_count(&self) -> Result<i64> {
        Ok(self.db.query_row(
            "SELECT count(*) FROM journal WHERE phase>=?",
            [crate::journal::RECOVERED],
            |r| r.get(0),
        )?)
    }
    pub fn recovered_stages(&self) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM receipt
             WHERE phase=2 OR attempt_id IS NULL OR length(attempt_id)<>16) AND NOT
             EXISTS(SELECT 1 FROM journal
             WHERE recovery_phase IS NOT NULL OR attempt_id IS NULL OR
             length(attempt_id)<>16)",
            [],
            |r| r.get(0),
        )?)
    }
}

type ReceiptHook = Box<dyn Fn(i64)>;
thread_local! {
    static RECEIPT_HOOK: std::cell::RefCell<Option<ReceiptHook>>=const {std::cell::RefCell::new(None)};
}
pub fn on_receipt_commit(hook: impl Fn(i64) + 'static) {
    RECEIPT_HOOK.set(Some(Box::new(hook)));
}
pub(crate) fn receipt_committed(phase: i64) {
    RECEIPT_HOOK.with_borrow(|hook| {
        if let Some(f) = hook {
            f(phase);
        }
    });
}

type JournalHook = Box<dyn Fn(&Catalog, i64, i64)>;
type JournalFault = (std::sync::Weak<Catalog>, i64, usize, crate::CommitError);
thread_local! {
    static JOURNAL_HOOK:std::cell::RefCell<Option<JournalHook>>=const{std::cell::RefCell::new(None)};
    static JOURNAL_FAULT:std::cell::RefCell<Option<JournalFault>>=const{std::cell::RefCell::new(None)};
}
pub fn on_journal_commit(hook: impl Fn(&Catalog, i64, i64) + 'static) {
    JOURNAL_HOOK.set(Some(Box::new(hook)));
}
pub fn fail_journal(
    c: &Arc<Catalog>,
    family: crate::journal::JournalFamily,
    n: usize,
    error: crate::CommitError,
) {
    JOURNAL_FAULT.set(Some((Arc::downgrade(c), family as i64, n, error)));
}
pub(crate) fn journal_attempt(
    c: &Catalog,
    f: i64,
    _phase: i64,
) -> std::result::Result<(), crate::CommitError> {
    JOURNAL_FAULT.with_borrow_mut(|fault| {
        if let Some((target, family, n, e)) = fault
            && std::ptr::eq(target.as_ptr(), c)
            && f == *family
        {
            *n = n.saturating_sub(1);
            if *n == 0 {
                let e = *e;
                *fault = None;
                return Err(e);
            }
        }
        Ok(())
    })
}
pub(crate) fn journal_committed(c: &Catalog, f: i64, phase: i64) {
    JOURNAL_HOOK.with_borrow(|hook| {
        if let Some(h) = hook {
            h(c, f, phase);
        }
    });
}

impl WriteTx<'_> {
    pub fn fixture_journal<R: crate::journal::JournalRecord>(&mut self, row: &R) -> Result<()> {
        let f = R::FAMILY as i64;
        let id = row.id();
        self.db.execute("INSERT INTO journal(family,id,ordinal,phase,rev,attempt_id,body) VALUES(?1,?2,(SELECT coalesce(max(ordinal),0)+1 FROM journal WHERE family=?1),?3,1,randomblob(16),?4)",params![f,id,row.phase(),serde_json::to_string(row)?])?;
        for name in row.names() {
            self.db.execute(
                "INSERT INTO journal_name VALUES(?,?,?)",
                params![name.to_ascii_lowercase(), f, id],
            )?;
        }
        self.index_subjects(row)?;
        for (kind, target) in row.refs() {
            self.db.execute(
                "INSERT INTO journal_ref VALUES(?,?,?,?)",
                params![f, id, kind as i64, target],
            )?;
        }
        self.replace_fences(&format!("j{f}:{id}"), &row.fences())
    }
}
thread_local! {
    static UNSETTLED:std::cell::RefCell<Option<(std::sync::Weak<Catalog>,i64,usize)>>=const{std::cell::RefCell::new(None)};
}
pub fn lose_settlement(c: &Arc<Catalog>, f: crate::journal::JournalFamily, n: usize) {
    UNSETTLED.set(Some((Arc::downgrade(c), f as i64, n)));
}
pub(crate) fn unsettled(c: &Catalog, f: i64) -> bool {
    UNSETTLED.with_borrow_mut(|slot| {
        if let Some((target, family, n)) = slot
            && std::ptr::eq(target.as_ptr(), c)
            && *family == f
        {
            *n = n.saturating_sub(1);
            if *n == 0 {
                *slot = None;
                return true;
            }
        }
        false
    })
}

#[cfg(feature = "test-support")]
thread_local! {
    static ASSET_ROWS: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

#[cfg(feature = "test-support")]
pub(crate) fn trace_open(db: &rusqlite::Connection) {
    use rusqlite::trace::{TraceEvent, TraceEventCodes};
    if ASSET_ROWS.get().is_some() {
        db.trace_v2(
            TraceEventCodes::SQLITE_TRACE_ROW,
            Some(|event| {
                if let TraceEvent::Row(stmt) = event
                    && let Some(count) = ASSET_ROWS.get()
                    && stmt
                        .sql()
                        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                        .any(|word| word.eq_ignore_ascii_case("asset"))
                {
                    ASSET_ROWS.set(Some(count + 1));
                }
            }),
        );
    }
}

#[cfg(feature = "test-support")]
pub fn trace_asset_rows<T>(open: impl FnOnce() -> T) -> (T, u64) {
    ASSET_ROWS.set(Some(0));
    let result = open();
    (result, ASSET_ROWS.take().unwrap_or_default())
}

pub fn with_temp_root<T, E: From<StoreError>>(
    run: impl FnOnce(&std::path::Path) -> std::result::Result<T, E>,
) -> std::result::Result<T, E> {
    let root = crate::pool::Temp::new()?;
    run(&root.0)
}
