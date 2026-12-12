use crate::{
    AssetPk, Catalog, ReadTx, Result, StoreError, Upsert, WriteTx, assets,
    materialize::{Inventory, Photo, zone},
    model::{AssetKey, LibrarySnapshot, TransferReceipt},
};
use rusqlite::params;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

#[derive(Debug)]
pub(crate) struct Temp(pub(crate) PathBuf);
impl Temp {
    pub(crate) fn new() -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let root = std::env::temp_dir().join(format!(
                "suwop-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match std::fs::create_dir(&root) {
                Ok(()) => return Ok(Self(root)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(e.into()),
            }
        }
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
impl Catalog {
    pub fn open_temp() -> Result<Arc<Self>> {
        let root = Temp::new()?;
        let mut c = Self::connect(&root.0)?;
        c.temp = Some(root);
        Ok(Arc::new(c))
    }
}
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
                let scope = tx.scope(s.provider, &s.scope)?;
                tx.upsert_assets(scope, &s.assets, Upsert::Verified)?;
                tx.db.execute(
                    "UPDATE scope SET access=?,scanned_at=? WHERE id=?",
                    params![s.access as i64, s.scanned_at, scope.0],
                )?;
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
    pub fn fixture_receipt(&mut self, r: &TransferReceipt) -> Result<()> {
        self.dirty.receipt_members(self.db, &r.id)?;
        let mut insert = self.db.prepare_cached(
            "INSERT OR REPLACE INTO receipt(id, created_at, phase, intent, destination_provider,
                 destination_scope, body)
             VALUES(?,?,?,?,?,?,?)",
        )?;
        insert.execute(params![
            r.id,
            r.created_at,
            r.phase as i64,
            r.intent as i64,
            r.destination_provider as i64,
            r.destination_scope,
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
        self.dirty.receipt_members(self.db, &r.id)
    }
    pub fn fixture_block(&mut self, key: &AssetKey, hard: bool, operate: bool) -> Result<()> {
        let pk = assets::lookup(self.db, key)?.ok_or(StoreError::Invalid)?;
        self.touch_old(pk)?;
        self.db.execute(
            "UPDATE asset SET hard_blocks=?,operate_blocks=? WHERE pk=?",
            params![hard, operate, pk],
        )?;
        self.refresh_eligibility(pk)
    }
}
impl ReadTx<'_> {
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
        self.matches(all.rows(zone(self.db)?))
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
            "SELECT p.*, t.text, t.ungated_text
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
                text: r.get(12)?,
                ungated_text: r.get(13)?,
            };
            if p != actual || p.members.len().cast_signed() != r.get::<_, isize>(1)? {
                return Ok(false);
            }
        }
        Ok(rows.next()?.is_none())
    }
}
