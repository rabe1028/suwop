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
impl crate::ReadTx<'_> {
    /// Limited inventories must never authorize a token fast path.
    pub fn apple_change_token(&self, name: &str) -> Result<Option<ChangeToken>> {
        use rusqlite::OptionalExtension;
        Ok(self.db.query_row(
            "SELECT change_token FROM scope WHERE provider=? AND name=? AND access=? AND change_token IS NOT NULL",
            params![Provider::Apple as i64, name, ScanAccess::Full as i64],
            |row| row.get(0).map(ChangeToken),
        ).optional()?)
    }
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
    /// A partial replacement (especially a limited one) can no longer be
    /// replayed from the previous full inventory's token after a crash.
    pub fn begin_apple_full_scan(&mut self, scope: ScopeId) -> Result<ScanId> {
        self.db.execute(
            "UPDATE scope SET change_token=NULL WHERE id=? AND provider=? AND change_token IS NOT NULL",
            params![scope.0, Provider::Apple as i64],
        )?;
        let scan = self.begin_scan(scope)?;
        self.fresh_apple_scan = self.db.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM scope s CROSS JOIN asset a INDEXED BY asset_scope
               WHERE s.provider=0 AND a.scope_id=s.id)",
            [],
            |row| row.get(0),
        )?;
        Ok(scan)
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
        self.clear_scan_rows(scope.0)?;
        self.db.execute(
            "INSERT OR REPLACE INTO active_scan(scope_id,generation) VALUES(?,?)",
            [scope.0, id],
        )?;
        Ok(ScanId(scope, id))
    }
    fn clear_scan_rows(&mut self, scope: i64) -> Result<()> {
        self.db
            .execute("DELETE FROM remote_seen WHERE scope_id=?", [scope])?;
        self.fresh_apple_scan = false;
        let removed = self
            .db
            .execute("DELETE FROM scan_seen WHERE scope_id=?", [scope])?;
        self.changes.scopes_changed |= !self.apple_ok && removed != 0;
        if self
            .db
            .table_exists(Some(rusqlite::TEMP_DB), c"live_scan")?
        {
            self.db
                .execute("DELETE FROM temp.live_scan WHERE scope=?", [scope])?;
        }
        Ok(())
    }
    pub fn hide_apple_preview(&mut self) -> Result<()> {
        self.fresh_apple_scan = false;
        self.db.execute(
            "DELETE FROM scan_seen WHERE scope_id IN (SELECT id FROM scope WHERE provider=0)",
            [],
        )?;
        self.changes.scopes_changed = true;
        Ok(())
    }
    pub fn cancel_scan(&mut self, scan: ScanId) -> Result<()> {
        self.cursor(scan)?;
        let ScanId(ScopeId(scope), _) = scan;
        self.db
            .execute("DELETE FROM active_scan WHERE scope_id=?", [scope])?;
        self.clear_scan_rows(scope)?;
        self.changes.scopes_changed = true;
        Ok(())
    }
    fn cursor(&self, ScanId(scope, id): ScanId) -> Result<i64> {
        self.db
            .prepare_cached("SELECT cursor FROM active_scan WHERE scope_id=? AND generation=?")?
            .query_row([scope.0, id], |r| r.get(0))
            .map_err(|_| StoreError::Stale)
    }
    pub fn scan_seen(&self, scan: ScanId, id: &str) -> Result<bool> {
        self.cursor(scan)?;
        Ok(self
            .db
            .prepare_cached(
                "SELECT EXISTS(SELECT 1 FROM asset a WHERE a.scope_id=? AND a.native_id=?
             AND (EXISTS(SELECT 1 FROM scan_seen WHERE scope_id=a.scope_id AND asset_pk=a.pk)
             OR EXISTS(SELECT 1 FROM remote_seen WHERE scope_id=a.scope_id AND asset_pk=a.pk)))",
            )?
            .query_row(params![scan.0.0, id], |r| r.get(0))?)
    }

    pub fn stage_live<'a, T: serde::Serialize + 'a>(
        &self,
        scan: ScanId,
        facts: impl Iterator<Item = (&'a str, Option<&'a str>, T)>,
    ) -> Result<()> {
        self.cursor(scan)?;
        self.db.execute_batch("CREATE TEMP TABLE IF NOT EXISTS live_scan(
            scope INTEGER,
            id TEXT, video TEXT, body BLOB NOT NULL, PRIMARY KEY(scope,id)) WITHOUT ROWID;
            CREATE INDEX IF NOT EXISTS temp.live_parents ON live_scan(scope,id) WHERE video IS NOT NULL;")?;
        let mut put = self.db.prepare_cached(
            "INSERT INTO live_scan VALUES(?,?,?,?)
            ON CONFLICT(scope,id) DO UPDATE SET video=excluded.video,body=excluded.body
            WHERE body<>excluded.body",
        )?;
        for (id, video, body) in facts {
            put.execute(params![scan.0.0, id, video, serde_json::to_vec(&body)?])?;
        }
        Ok(())
    }

    pub fn live_pairs<T: serde::de::DeserializeOwned>(
        &self,
        scan: ScanId,
        after: &str,
    ) -> Result<Vec<(T, T)>> {
        self.cursor(scan)?;
        let mut q = self.db.prepare_cached(
            "SELECT p.body,v.body FROM live_scan p
            JOIN live_scan v ON v.scope=p.scope AND v.id=p.video AND v.video IS NULL
            WHERE p.scope=? AND p.video IS NOT NULL AND p.id>? ORDER BY p.id LIMIT 250",
        )?;
        let mut rows = q.query(params![scan.0.0, after])?;
        let mut pairs = Vec::new();
        while let Some(row) = rows.next()? {
            pairs.push((
                serde_json::from_slice(&row.get::<_, Vec<u8>>(0)?)?,
                serde_json::from_slice(&row.get::<_, Vec<u8>>(1)?)?,
            ));
        }
        Ok(pairs)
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
             AND asset_pk=a.pk)
             AND NOT EXISTS(SELECT 1 FROM remote_seen
             WHERE scope_id=a.scope_id AND asset_pk=a.pk) ORDER BY pk LIMIT 513",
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
                self.set_full_access(ScopeId(scope), true)?;
            }
        }
        self.restore_past(scope)?;
        self.detach_confirmed_removed(scope)?;
        self.db
            .execute("DELETE FROM active_scan WHERE scope_id=?", [scope])?;
        self.clear_scan_rows(scope)?;
        self.changes.scopes_changed = true;
        Ok(ScanReport {
            removed,
            finished: true,
        })
    }
}
