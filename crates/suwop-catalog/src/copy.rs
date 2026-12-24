//! Bounded reads for one source library and one destination account.
use crate::{
    ReadTx, Result, assets,
    model::{AssetKey, Provider, StoredAsset},
};
use rusqlite::params;

impl ReadTx<'_> {
    /// Include blocked matches in the ambiguity check. Never turn a protected
    /// or offline duplicate into evidence that the destination lacks a file.
    pub fn original_matches(
        &self,
        provider: Provider,
        scope: &str,
        hash: &str,
    ) -> Result<Vec<StoredAsset>> {
        let bytes = assets::checksum(Some(hash)).ok_or(crate::StoreError::Invalid)?;
        let mut q = self.db.prepare_cached(
            "SELECT r.asset_pk FROM asset_resource r INDEXED BY resource_sha1
            JOIN asset a ON a.pk=r.asset_pk JOIN scope s ON s.id=a.scope_id
            WHERE r.role<>4 AND r.sha1=? AND s.provider=? AND s.name=? LIMIT 2",
        )?;
        let rows = q.query_map(params![bytes, provider as i64, scope], |r| {
            r.get::<_, i64>(0)
        })?;
        rows.map(|pk| assets::load(self.db, pk?)).collect()
    }

    /// Amazon listing revisions end in |MD5|length, even before indexing.
    /// A possible overlap only vetoes a write. It never proves a copy.
    pub fn amazon_overlap(&self, scope: &str, md5: &str, bytes: u64) -> Result<bool> {
        if md5.len() != 32 || !md5.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(crate::StoreError::Invalid);
        }
        let suffix = format!("|{md5}|{bytes}");
        self.db.prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM asset a JOIN scope s ON a.scope_id=s.id
                WHERE s.provider=?1 AND s.name=?2 AND substr(a.revision,-length(?3))=?3 COLLATE NOCASE)"
        )?.query_row(params![Provider::Amazon as i64, scope, suffix], |row| row.get(0)).map_err(Into::into)
    }

    /// High-water mark is an insertion ID, independent of capture dates.
    pub fn apple_copy_page(
        &self,
        scope: &str,
        after: i64,
        raw_only: bool,
        search: &str,
    ) -> Result<Vec<(i64, AssetKey)>> {
        let mut q=self.db.prepare_cached("SELECT a.pk,a.native_id FROM asset a JOIN scope s ON a.scope_id=s.id
          WHERE s.provider=?1 AND s.name=?2 AND a.pk>?3 AND a.eligible AND a.photo_id IS NOT NULL
            AND a.operate_blocks=0 AND NOT a.duplicate_in_scan AND a.apple_visibility=1
            AND a.inventory_complete AND NOT a.is_offline
            AND NOT EXISTS (SELECT 1 FROM fence f WHERE f.provider=s.provider AND f.scope=s.name AND f.native_id=a.native_id)
            AND (NOT ?4 OR (a.fingerprints_complete AND EXISTS (SELECT 1 FROM asset_resource r WHERE r.asset_pk=a.pk AND r.role=1)))
            AND (?5='' OR EXISTS (SELECT 1 FROM asset_resource n WHERE n.asset_pk=a.pk AND instr(lower(n.name),lower(?5))>0))
          ORDER BY a.pk LIMIT 128")?;
        let rows = q.query_map(
            params![Provider::Apple as i64, scope, after, raw_only, search],
            |r| {
                Ok((
                    r.get(0)?,
                    AssetKey {
                        provider: Provider::Apple,
                        scope: scope.into(),
                        asset_id: r.get(1)?,
                    },
                ))
            },
        )?;
        rows.collect::<rusqlite::Result<_>>().map_err(Into::into)
    }
}

// Apple scope is immutable in a catalog. A change to the local revision
// invalidates this scheduling mark without touching any origin evidence.
impl crate::WriteTx<'_> {
    pub fn defer_shared(&mut self, a: &crate::model::StoredAsset) -> crate::Result<()> {
        let Some(pk) = assets::lookup(self.db, &a.key)? else {
            return Err(crate::StoreError::Stale);
        };
        let hash: i64 = self
            .db
            .prepare_cached("SELECT scan_hash FROM asset WHERE pk=?")?
            .query_row([pk], |r| r.get(0))?;
        let key = format!("apple.shared.v1.{pk}");
        let rev = self.read().kv::<i64>(&key)?.map(|v| v.rev);
        self.put_kv(&key, &hash, rev)?;
        Ok(())
    }
    pub fn clear_shared_index(&mut self) -> crate::Result<()> {
        self.db.execute(
            "DELETE FROM kv WHERE key GLOB 'apple.shared.v1.*' OR key='apple.index.v1'",
            [],
        )?;
        Ok(())
    }
}
impl ReadTx<'_> {
    pub fn shared_mark(&self, key: &AssetKey) -> Result<bool> {
        let Some(pk) = assets::lookup(self.db, key)? else {
            return Ok(false);
        };
        self.db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM asset a JOIN kv k
         ON k.key='apple.shared.v1.'||a.pk AND k.body=cast(a.scan_hash as text) WHERE a.pk=?)",
                [pk],
                |r| r.get(0),
            )
            .map_err(Into::into)
    }

    pub fn shared_count(&self, scope: &str) -> crate::Result<u32> {
        self.db
            .query_row(
                "SELECT count(*) FROM scope s JOIN asset a ON a.scope_id=s.id
          JOIN kv k ON k.key='apple.shared.v1.'||a.pk AND k.body=cast(a.scan_hash as text)
          WHERE s.provider=? AND s.name=? AND a.eligible AND a.photo_id IS NOT NULL
          AND NOT a.fingerprints_complete AND a.apple_visibility=1 AND a.operate_blocks=0",
                params![Provider::Apple as i64, scope],
                |r| r.get(0),
            )
            .map_err(Into::into)
    }
}
