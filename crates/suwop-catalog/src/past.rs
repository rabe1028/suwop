//! Historical Apple evidence is private to the scheduler. Never put these
//! hashes in `asset_resource`, where they could join photos or authorize writes.
use crate::{
    ReadTx, Result, WriteTx, assets,
    model::{
        AssetKey, PhotoResource, Provider, ScanAccess, StoredAsset, TransferPhase, normalize_sha1,
    },
};
use rusqlite::params;

fn key(pk: i64) -> String {
    format!("apple.past.v1.{pk}")
}

// ApplePhotos.swift emits latitude|longitude|modified|captured|dimensions|
// subtypes|favorite|manifest. Resource names may themselves contain pipes.
fn shape(revision: &str) -> Option<(&str, &str, &str, &str)> {
    let mut fields = revision.splitn(8, '|');
    let capture = fields.nth(3)?;
    let dimensions = fields.next()?;
    let subtypes = fields.next()?;
    if !matches!(fields.next()?, "true" | "false") {
        return None;
    }
    let manifest = fields.next()?;
    (!manifest.is_empty() && !dimensions.is_empty() && !subtypes.is_empty())
        .then_some((capture, dimensions, subtypes, manifest))
}

fn compatible(old: &StoredAsset, current: &StoredAsset) -> bool {
    old.key == current.key
        && old.key.provider == Provider::Apple
        && old.content_visible()
        && current.content_visible()
        && old.inventory_complete
        && current.inventory_complete
        && !old.is_offline
        && !current.is_offline
        && shape(&old.revision).is_some_and(|s| Some(s) == shape(&current.revision))
        && old.resources.len() == current.resources.len()
        && old
            .resources
            .iter()
            .zip(&current.resources)
            .all(|(a, b)| a.id == b.id && a.name == b.name && a.role == b.role)
}

fn fits(parts: &[PhotoResource], current: &StoredAsset) -> bool {
    parts.len() == current.originals().count()
        && !parts.is_empty()
        && parts.iter().zip(current.originals()).all(|(a, b)| {
            matches!(a.bytes, Some(1..))
                && normalize_sha1(a.sha1.as_deref()).is_some()
                && b.bytes.is_none_or(|n| Some(n) == a.bytes)
                && (b.sha1.is_none()
                    || normalize_sha1(b.sha1.as_deref()) == normalize_sha1(a.sha1.as_deref()))
        })
}

impl ReadTx<'_> {
    pub fn past_mark(&self, k: &AssetKey) -> Result<bool> {
        let Some(pk) = assets::lookup(self.db, k)? else {
            return Ok(false);
        };
        Ok(self
            .db
            .prepare_cached("SELECT EXISTS(SELECT 1 FROM kv WHERE key=?)")?
            .query_row([key(pk)], |row| row.get(0))?)
    }
}

impl WriteTx<'_> {
    pub(crate) fn clear_past(&mut self, pk: i64) -> Result<()> {
        self.db
            .prepare_cached("DELETE FROM kv WHERE key=?")?
            .execute([key(pk)])?;
        Ok(())
    }

    pub(crate) fn update_past(
        &mut self,
        pk: i64,
        old: &StoredAsset,
        current: &StoredAsset,
        duplicate: bool,
    ) -> Result<()> {
        if duplicate || current.fingerprints_complete() || !compatible(old, current) {
            return self.clear_past(pk);
        }
        let saved = self.read().kv::<Vec<PhotoResource>>(&key(pk))?;
        if old.fingerprints_complete() && old.revision != current.revision {
            let parts: Vec<_> = old.originals().cloned().collect();
            if fits(&parts, current) {
                self.put_kv(&key(pk), &parts, saved.map(|v| v.rev))?;
                return Ok(());
            }
        }
        if saved.is_some_and(|v| !fits(&v.value, current)) {
            self.clear_past(pk)?;
        }
        Ok(())
    }

    // One transaction with the first successful full-access Apple observation.
    // A later removal or structural change must never revive an old receipt.
    pub(crate) fn restore_past(&mut self, scope: i64) -> Result<()> {
        const DONE: &str = "apple.pastSeed.v1";
        if self.read().kv::<bool>(DONE)?.is_some()
            || !self.db.query_row(
                "SELECT EXISTS(SELECT 1 FROM scope WHERE id=? AND provider=? AND access=?)",
                params![scope, Provider::Apple as i64, ScanAccess::Full as i64],
                |r| r.get::<_, bool>(0),
            )?
        {
            return Ok(());
        }
        let mut stmt = self.db.prepare(
            "SELECT a.pk FROM scope s JOIN receipt_member m ON m.provider=s.provider AND m.scope=s.name
             JOIN receipt r ON r.id=m.receipt_id JOIN asset a ON a.scope_id=s.id AND a.native_id=m.native_id
             WHERE s.id=? AND m.side=0 AND r.phase=? AND NOT a.fingerprints_complete AND NOT a.duplicate_in_scan
             GROUP BY a.pk HAVING count(*)=1")?;
        let rows = stmt.query_map(params![scope, TransferPhase::Copied as i64], |r| {
            r.get::<_, i64>(0)
        })?;
        for row in rows {
            let pk = row?;
            let current = assets::load(self.db, pk)?;
            for receipt in self
                .read()
                .receipts_touching(std::slice::from_ref(&current.key))?
            {
                if receipt.phase == TransferPhase::Copied
                    && let Some(old) = receipt.source.iter().find(|a| a.key == current.key)
                    && !self.read().past_mark(&current.key)?
                {
                    self.update_past(pk, old, &current, false)?;
                }
            }
        }
        self.put_kv(DONE, &true, None)?;
        Ok(())
    }
}
