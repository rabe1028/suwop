use crate::{
    Result, ScopeId, StoreError, Upsert, UpsertReport, WriteTx,
    model::{Provider, ScanAccess, StoredAsset},
};
use rusqlite::params;
use std::sync::atomic::{AtomicI64, Ordering};

#[derive(Debug, Clone, Copy)]
pub struct ScanId(ScopeId, i64);
#[derive(Debug, Clone)]
pub struct ChangeToken(pub Vec<u8>);
#[derive(Debug, Clone)]
pub enum ScanEnd {
    Full {
        access: ScanAccess,
        scanned_at: f64,
        token: Option<ChangeToken>,
    },
    Delta {
        token: ChangeToken,
    },
}
#[derive(Debug)]
pub struct ScanReport {
    pub removed: usize,
    pub finished: bool,
}
impl WriteTx<'_> {
    pub fn scope(&mut self, p: Provider, name: &str) -> Result<ScopeId> {
        let mut used = 0u64;
        let mut stmt = self
            .db
            .prepare_cached("SELECT id,bit,provider,name FROM scope")?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            if r.get::<_, i64>(2)? == p as i64 && r.get::<_, String>(3)? == name {
                return Ok(ScopeId(r.get(0)?));
            }
            used |= 1u64 << r.get::<_, u32>(1)?;
        }
        if used.trailing_ones() >= 63 {
            return Err(StoreError::Invalid);
        }
        if p == Provider::Apple {
            self.db.execute(
                "INSERT OR IGNORE INTO kv(key,body) VALUES('apple.scope',?)",
                [serde_json::to_string(name)?],
            )?;
        }
        self.db.execute(
            "INSERT INTO scope(bit,provider,name,access) VALUES(?,?,?,2)",
            params![used.trailing_ones(), p as i64, name],
        )?;
        self.changes.scopes_changed = true;
        Ok(ScopeId(self.db.last_insert_rowid()))
    }
    pub fn begin_scan(&mut self, scope: ScopeId) -> Result<ScanId> {
        static NEXT: AtomicI64 = AtomicI64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        if !self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM scope WHERE id=?)",
            [scope.0],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(StoreError::Invalid);
        }
        self.db
            .execute("DELETE FROM scan_seen WHERE scope_id=?", [scope.0])?;
        self.db.execute(
            "INSERT OR REPLACE INTO active_scan(scope_id,generation) VALUES(?,?)",
            [scope.0, id],
        )?;
        Ok(ScanId(scope, id))
    }
    pub fn cancel_scan(&mut self, scan: ScanId) -> Result<()> {
        self.cursor(scan)?;
        let ScanId(ScopeId(scope), _) = scan;
        self.db
            .execute("DELETE FROM active_scan WHERE scope_id=?", [scope])?;
        self.db
            .execute("DELETE FROM scan_seen WHERE scope_id=?", [scope])?;
        self.changes.scopes_changed = true;
        Ok(())
    }
    fn cursor(&self, ScanId(scope, id): ScanId) -> Result<i64> {
        self.db
            .prepare_cached("SELECT cursor FROM active_scan WHERE scope_id=? AND generation=?")?
            .query_row([scope.0, id], |r| r.get(0))
            .map_err(|_| StoreError::Stale)
    }
    pub fn scan_batch(
        &mut self,
        scan: ScanId,
        batch: &[StoredAsset],
        absent: &[String],
    ) -> Result<UpsertReport> {
        if self.cursor(scan)? != 0 {
            return Err(StoreError::Stale);
        }
        let scope = scan.0;
        let mut report = self.put_batch(scope, batch, Upsert::Scan, true)?;
        for id in absent {
            use rusqlite::OptionalExtension;
            if let Some(pk) = self
                .db
                .prepare_cached("SELECT pk FROM asset WHERE scope_id=? AND native_id=?")?
                .query_row(params![scope.0, id], |r| r.get(0))
                .optional()?
            {
                self.remove(pk)?;
                report.removed += 1;
            }
        }
        Ok(report)
    }
    /// Repeat in a fresh write until finished. The token advances only on the final batch.
    pub fn finish_scan(&mut self, scan: ScanId, end: &ScanEnd) -> Result<ScanReport> {
        let cursor = self.cursor(scan)?;
        let ScopeId(scope) = scan.0;
        let mut removed = 0;
        match end {
            ScanEnd::Full {
                access,
                scanned_at,
                token,
            } => {
                if *access == ScanAccess::Unavailable || !scanned_at.is_finite() {
                    return Err(StoreError::Invalid);
                }
                let keys = self
                    .db
                    .prepare_cached(
                        "SELECT pk
             FROM asset a
             WHERE scope_id=?
             AND pk>?
             AND NOT EXISTS(SELECT 1
             FROM scan_seen
             WHERE scope_id=a.scope_id
             AND asset_pk=a.pk) ORDER BY pk LIMIT 513",
                    )?
                    .query_map([scope, cursor], |r| r.get(0))?
                    .collect::<rusqlite::Result<Vec<i64>>>()?;
                for &pk in keys.iter().take(512) {
                    self.remove(pk)?;
                    removed += 1;
                }
                if keys.len() > 512 {
                    self.db.execute(
                        "UPDATE active_scan SET cursor=? WHERE scope_id=?",
                        [keys[511], scope],
                    )?;
                    return Ok(ScanReport {
                        removed,
                        finished: false,
                    });
                }
                self.db.execute(
                    "UPDATE scope SET access=?,scanned_at=?,change_token=? WHERE id=?",
                    params![
                        *access as i64,
                        scanned_at,
                        token.as_ref().map(|t| &t.0),
                        scope
                    ],
                )?;
                self.set_full_access(ScopeId(scope), *access == ScanAccess::Full)?;
            }
            ScanEnd::Delta { token } => {
                if cursor != 0 {
                    return Err(StoreError::Stale);
                }
                self.db.execute(
                    "UPDATE scope SET change_token=? WHERE id=?",
                    params![token.0, scope],
                )?;
            }
        }
        self.detach_confirmed_removed(scope)?;
        self.db
            .execute("DELETE FROM active_scan WHERE scope_id=?", [scope])?;
        self.db
            .execute("DELETE FROM scan_seen WHERE scope_id=?", [scope])?;
        self.changes.scopes_changed = true;
        Ok(ScanReport {
            removed,
            finished: true,
        })
    }
}
