use crate::{
    ReadTx, Result, StoreError, WriteTx,
    model::{
        AppleVisibility, AssetKey, ImmichStackMembership, ImmichStackState, ImmichVisibility,
        PhotoResource, Provider, ResourceRole, StoredAsset, hex, normalize_sha1,
    },
};
use rusqlite::{Connection, OptionalExtension, Row, params};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct AssetPk(pub i64);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScopeId(pub i64);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Upsert {
    Scan,
    Verified,
    Fingerprints,
}
#[derive(Debug, Default)]
pub struct UpsertReport {
    pub changed: usize,
    pub removed: usize,
}

pub(crate) fn provider(code: u8) -> rusqlite::Result<Provider> {
    Provider::stored(code).ok_or(rusqlite::Error::InvalidQuery)
}
fn decode<T: Clone>(values: &[T], code: u8) -> rusqlite::Result<T> {
    values
        .get(usize::from(code))
        .cloned()
        .ok_or(rusqlite::Error::InvalidQuery)
}
fn resource(r: &Row<'_>) -> rusqlite::Result<PhotoResource> {
    use ResourceRole::{Auxiliary, Image, LiveVideo, RawImage, Video};
    Ok(PhotoResource {
        id: r.get(0)?,
        name: r.get(1)?,
        role: decode(&[Image, RawImage, Video, LiveVideo, Auxiliary], r.get(2)?)?,
        sha1: r.get::<_, Option<Vec<u8>>>(3)?.map(|v| hex(&v)),
        bytes: r.get::<_, Option<i64>>(4)?.map(i64::cast_unsigned),
    })
}
pub(crate) fn checksum(input: Option<&str>) -> Option<Vec<u8>> {
    let s = normalize_sha1(input)?;
    (0..40)
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}
pub(crate) fn lookup(db: &Connection, key: &AssetKey) -> Result<Option<i64>> {
    Ok(db
        .prepare_cached(
            "SELECT pk
             FROM scope s
             JOIN asset a ON a.scope_id=s.id
             WHERE s.provider=?
             AND s.name=?
             AND a.native_id=?",
        )?
        .query_row(params![key.provider as i64, key.scope, key.asset_id], |r| {
            r.get(0)
        })
        .optional()?)
}
pub(crate) fn load(db: &Connection, pk: i64) -> Result<StoredAsset> {
    use ImmichStackState::{Stacked, Unknown, Unstacked};
    use ImmichVisibility::{Archive, Locked, Timeline};
    let mut a = db
        .prepare_cached(
            "SELECT s.provider, s.name, a.native_id, a.revision, a.name, a.captured_at,
                 a.modified_at, a.is_favorite, a.latitude, a.longitude,
                 a.inventory_complete, a.is_offline, a.deletion_blockers,
                 a.apple_visibility, a.immich_visibility, a.immich_parent_revision,
                 a.immich_stack, a.stack_id, a.stack_primary, a.stack_count
             FROM asset a
             JOIN scope s ON s.id=a.scope_id
             WHERE a.pk=?",
        )?
        .query_row([pk], |r| {
            Ok(StoredAsset {
                key: AssetKey {
                    provider: provider(r.get(0)?)?,
                    scope: r.get(1)?,
                    asset_id: r.get(2)?,
                },
                revision: r.get(3)?,
                name: r.get(4)?,
                captured_at: r.get(5)?,
                modified_at: r.get(6)?,
                is_favorite: r.get(7)?,
                latitude: r.get(8)?,
                longitude: r.get(9)?,
                inventory_complete: r.get(10)?,
                is_offline: r.get(11)?,
                deletion_blockers: serde_json::from_str(r.get_ref(12)?.as_str()?)
                    .map_err(|_| rusqlite::Error::InvalidQuery)?,
                apple_visibility: decode(
                    &[
                        AppleVisibility::Unknown,
                        AppleVisibility::Visible,
                        AppleVisibility::Hidden,
                    ],
                    r.get(13)?,
                )?,
                immich_visibility: r
                    .get::<_, Option<u8>>(14)?
                    .map(|v| decode(&[Timeline, Archive, Locked], v))
                    .transpose()?,
                immich_parent_revision: r.get(15)?,
                immich_stack: decode(&[Unknown, Unstacked, Stacked], r.get(16)?)?,
                immich_stack_membership: if let Some(id) = r.get(17)? {
                    Some(ImmichStackMembership {
                        id,
                        primary_asset_id: r.get(18)?,
                        asset_count: r.get::<_, i64>(19)?.cast_unsigned(),
                    })
                } else {
                    None
                },
                resources: vec![],
            })
        })?;
    a.resources = db
        .prepare_cached(
            "SELECT native_id, name, role, sha1, bytes, instant_bits
             FROM asset_resource
             WHERE asset_pk=? ORDER BY ordinal",
        )?
        .query_map([pk], |r| {
            if let Some(bits) = r.get::<_, Option<i64>>(5)? {
                a.captured_at = Some(f64::from_bits(bits.cast_unsigned()));
            }
            resource(r)
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(a)
}
impl ReadTx<'_> {
    /// Authorize the exact revision and read its Immich settings from one
    /// snapshot. Replacing credentials must invalidate pending native reads.
    pub fn analysis_connection(&self, key: &AssetKey, revision: &str) -> Result<Option<String>> {
        self.db.prepare_cached(
            "SELECT (SELECT json_extract(body,'$.settings') FROM connection WHERE kind=0 AND id=s.name)
             FROM scope s JOIN asset a ON a.scope_id=s.id
             WHERE s.provider=?1 AND s.name=?2 AND a.native_id=?3 AND a.revision=?4
               AND a.analysis_ready"
        )?.query_row(params![key.provider as i64, key.scope, key.asset_id, revision], |row| row.get(0))
            .optional()?.ok_or(StoreError::Stale)
    }

    pub fn pending_embeddings(
        &self,
        model: &str,
        limit: u32,
    ) -> Result<Vec<(i64, i64, StoredAsset)>> {
        if !(1..=32).contains(&limit) {
            return Err(StoreError::Invalid);
        }
        let mut query=self.db.prepare("SELECT j.id,j.generation,a.pk FROM jobs j
            JOIN asset a ON a.analysis_id=j.asset AND a.analysis_revision=j.revision AND a.analysis_ready
            JOIN models m ON m.latest=j.generation JOIN generations g ON g.id=j.generation
            WHERE m.id=?1 AND j.state='awaiting' AND g.state='building'
            ORDER BY j.id LIMIT MIN(?2,(SELECT g.batch_rows FROM models m JOIN generations g ON g.id=m.latest WHERE m.id=?1))")?;
        query
            .query_map(params![model, limit], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?
            .map(|row| {
                let (id, generation, pk) = row?;
                Ok((id, generation, load(self.db, pk)?))
            })
            .collect()
    }
    pub fn asset(&self, key: &AssetKey) -> Result<Option<StoredAsset>> {
        lookup(self.db, key)?
            .map(|pk| load(self.db, pk))
            .transpose()
    }
}
pub(crate) fn signature(a: &StoredAsset) -> Option<Vec<u8>> {
    if !a.fingerprints_complete() {
        return None;
    }
    let mut list: Vec<_> = a
        .originals()
        .map(|r| (r.role as u8, normalize_sha1(r.sha1.as_deref()), r.bytes))
        .collect();
    list.sort_unstable();
    Some(Sha256::digest(serde_json::to_vec(&list).ok()?).to_vec())
}
#[allow(clippy::cast_possible_truncation)]
fn cell(a: &StoredAsset) -> Option<i64> {
    let (x, y) = (a.latitude?, a.longitude?);
    ((-90.0..=90.).contains(&x) && (-180.0..=180.).contains(&y))
        .then(|| ((x * 100.).round() as i64) * 100_000 + (y * 100.).round() as i64)
}
fn preserve(old: &StoredAsset, a: &mut StoredAsset) {
    if old.revision == a.revision
        && old.fingerprints_complete()
        && a.inventory_complete
        && !a.is_offline
        && old.resources.len() == a.resources.len()
        && old.resources.iter().zip(&a.resources).all(|(o, n)| {
            o.id == n.id
                && o.role == n.role
                && o.name == n.name
                && n.bytes.is_none_or(|b| Some(b) == o.bytes)
                && n.sha1
                    .as_ref()
                    .is_none_or(|_| normalize_sha1(n.sha1.as_deref()) == o.sha1)
        })
    {
        for (o, n) in old.resources.iter().zip(&mut a.resources) {
            if n.sha1.is_none() {
                n.sha1.clone_from(&o.sha1);
                n.bytes = o.bytes;
            }
        }
    }
}
impl WriteTx<'_> {
    pub fn upsert_assets(
        &mut self,
        scope: ScopeId,
        assets: &[StoredAsset],
        mode: Upsert,
    ) -> Result<UpsertReport> {
        self.put_batch(scope, assets, mode, false)
    }
    pub(crate) fn put_batch(
        &mut self,
        scope: ScopeId,
        assets: &[StoredAsset],
        mode: Upsert,
        scan: bool,
    ) -> Result<UpsertReport> {
        let (p, name, unavailable): (Provider, String, bool) = self
            .db
            .prepare_cached("SELECT provider,name,access=2 FROM scope WHERE id=?")?
            .query_row([scope.0], |r| {
                Ok((provider(r.get(0)?)?, r.get(1)?, r.get(2)?))
            })?;
        // A non-scan write can introduce an unwitnessed Apple row. Also
        // fail closed if the caller catches a partially applied batch.
        let fresh = self.fresh_apple_scan;
        if p == Provider::Apple {
            self.fresh_apple_scan = false;
        }
        let mut report = UpsertReport::default();
        for a in assets {
            if a.key.provider != p || a.key.scope != name {
                return Err(StoreError::Invalid);
            }
            let mut lookup = self.db.prepare_cached(
                "SELECT pk, scan_hash, duplicate_in_scan FROM asset
                 WHERE scope_id=? AND native_id=?",
            )?;
            let old: Option<(i64, i64, bool)> = lookup
                .query_row(params![scope.0, a.key.asset_id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })
                .optional()?;
            let duplicate = if scan && let Some((pk, _, _)) = old {
                let mut seen = self.db.prepare_cached(
                    "SELECT EXISTS(SELECT 1 FROM scan_seen WHERE scope_id=? AND asset_pk=?)",
                )?;
                p == Provider::Apple && seen.query_row([scope.0, pk], |r| r.get(0))?
            } else {
                old.is_some_and(|v| v.2)
            };
            let digest = Sha256::digest(serde_json::to_vec(a)?);
            let hash = i64::from_be_bytes(digest[..8].try_into().map_err(|_| StoreError::Invalid)?);
            let pk = if let Some((pk, h, d)) = old
                && mode == Upsert::Scan
                && h == hash
                && d == duplicate
            {
                if scan && unavailable {
                    self.project(pk)?;
                }
                pk
            } else {
                let mut fresh = std::borrow::Cow::Borrowed(a);
                if let Some((pk, _, _)) = old {
                    self.touch_old(pk)?;
                    if mode == Upsert::Scan || p == Provider::Apple {
                        let previous = load(self.db, pk)?;
                        if mode == Upsert::Scan {
                            preserve(&previous, fresh.to_mut());
                        }
                        if p == Provider::Apple {
                            self.update_past(pk, &previous, &fresh, duplicate)?;
                        }
                    }
                }
                let pk = self.store(scope, &fresh, hash, duplicate, old.map(|v| v.0))?;
                self.recount(pk, &fresh)?;
                report.changed += 1;
                pk
            };
            if scan {
                let inserted = self
                    .db
                    .prepare_cached(if p == Provider::Apple {
                        "INSERT OR IGNORE INTO scan_seen VALUES(?,?)"
                    } else {
                        "INSERT OR IGNORE INTO remote_seen VALUES(?,?)"
                    })?
                    .execute([scope.0, pk])?;
                // Even a hash hit becomes visible for the first time in this gated scan.
                self.changes.scopes_changed |=
                    !self.apple_ok && p == Provider::Apple && inserted != 0;
            }
        }
        if scan && p == Provider::Apple {
            self.fresh_apple_scan = fresh;
        }
        Ok(report)
    }
    fn store(
        &self,
        scope: ScopeId,
        a: &StoredAsset,
        hash: i64,
        duplicate: bool,
        existing: Option<i64>,
    ) -> Result<i64> {
        let stack = a.immich_stack_membership.as_ref();
        let analysis = crate::outbox::identity(&a.key)?;
        self.db
            .prepare_cached(
                "INSERT INTO asset(scope_id, native_id, revision, name, captured_at, modified_at,
                 is_favorite, latitude, longitude, inventory_complete, is_offline,
                 deletion_blockers, apple_visibility, immich_visibility,
                 immich_parent_revision, immich_stack, stack_id, stack_primary,
                 stack_count, scan_hash, fingerprints_complete,
                 geo_cell, duplicate_in_scan, analysis_id, analysis_revision, eligible)
             VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,0)
             ON CONFLICT(scope_id, native_id) DO UPDATE SET revision=excluded.revision,
                 name=excluded.name, captured_at=excluded.captured_at,
                 modified_at=excluded.modified_at, is_favorite=excluded.is_favorite,
                 latitude=excluded.latitude, longitude=excluded.longitude,
                 inventory_complete=excluded.inventory_complete,
                 is_offline=excluded.is_offline,
                 deletion_blockers=excluded.deletion_blockers,
                 apple_visibility=excluded.apple_visibility,
                 immich_visibility=excluded.immich_visibility,
                 immich_parent_revision=excluded.immich_parent_revision,
                 immich_stack=excluded.immich_stack, stack_id=excluded.stack_id,
                 stack_primary=excluded.stack_primary,
                 stack_count=excluded.stack_count, scan_hash=excluded.scan_hash,
                 fingerprints_complete=excluded.fingerprints_complete,
                 geo_cell=excluded.geo_cell,
                 duplicate_in_scan=excluded.duplicate_in_scan,
                 analysis_revision=excluded.analysis_revision",
            )?
            .execute(params![
                scope.0,
                a.key.asset_id,
                a.revision,
                a.name,
                a.captured_at,
                a.modified_at,
                a.is_favorite,
                a.latitude,
                a.longitude,
                a.inventory_complete,
                a.is_offline,
                serde_json::to_string(&a.deletion_blockers)?,
                a.apple_visibility as i64,
                a.immich_visibility.map(|v| v as i64),
                a.immich_parent_revision,
                a.immich_stack.clone() as i64,
                stack.map(|s| &s.id),
                stack.map(|s| &s.primary_asset_id),
                stack.map(|s| s.asset_count.cast_signed()),
                hash,
                a.fingerprints_complete(),
                cell(a),
                duplicate,
                analysis,
                analysis.map(|_| crate::outbox::digest(&a.revision))
            ])?;
        let pk = if let Some(pk) = existing {
            if !a.content_visible() || a.immich_visibility == Some(ImmichVisibility::Locked) {
                self.forget_facts(pk)?;
            }
            self.db
                .prepare_cached("DELETE FROM asset_resource WHERE asset_pk=?")?
                .execute([pk])?;
            pk
        } else {
            self.db.last_insert_rowid()
        };
        let mut insert = self
            .db
            .prepare_cached("INSERT INTO asset_resource VALUES(?,?,?,?,?,?,?,?,?)")?;
        for (i, r) in a.resources.iter().enumerate() {
            let instant = a
                .captured_at
                .filter(|d| {
                    d.is_finite()
                        && !r.name.is_empty()
                        && matches!(r.role, ResourceRole::Image | ResourceRole::RawImage)
                })
                .map(|d| d.to_bits().cast_signed());
            insert.execute(params![
                pk,
                i.cast_signed(),
                r.id,
                r.name,
                r.role as i64,
                checksum(r.sha1.as_deref()),
                r.bytes.map(u64::cast_signed),
                instant.map(|_| r.name.to_lowercase()),
                instant
            ])?;
        }
        Ok(pk)
    }
    pub(crate) fn refresh_eligibility(&mut self, pk: i64) -> Result<()> {
        self.db
            .prepare_cached(
                "UPDATE asset SET eligible=hard_blocks=0
             AND (soft_blocks+duplicate_in_scan=0 OR EXISTS(SELECT 1
             FROM presentation_grant
             WHERE asset_pk=asset.pk))
             AND EXISTS(SELECT 1
             FROM scope s
             WHERE s.id=asset.scope_id
             AND (s.provider<>0 OR s.name=(SELECT json_extract(body,'$')
             FROM kv
             WHERE key='apple.scope')))
             WHERE pk=?",
            )?
            .execute([pk])?;
        self.dirty.touched.insert(pk);
        Ok(())
    }
    pub fn remove_assets(&mut self, keys: &[AssetKey]) -> Result<usize> {
        let mut n = 0;
        for k in keys {
            if let Some(pk) = lookup(self.db, k)? {
                self.remove(pk)?;
                n += 1;
            }
        }
        Ok(n)
    }
    pub(crate) fn remove(&mut self, pk: i64) -> Result<()> {
        self.clear_past(pk)?;
        self.touch_old(pk)?;
        crate::facets::put(self.db, pk, &[], false)?;
        self.db
            .prepare_cached(
                "DELETE FROM scan_seen
             WHERE scope_id=(SELECT scope_id
             FROM asset
             WHERE pk=?1)
             AND asset_pk=?1",
            )?
            .execute([pk])?;
        self.db
            .prepare_cached("DELETE FROM remote_seen WHERE asset_pk=?")?
            .execute([pk])?;
        let id: Option<i64> = self
            .db
            .prepare_cached("DELETE FROM asset WHERE pk=? RETURNING analysis_id")?
            .query_row([pk], |r| r.get(0))?;
        if let Some(id) = id {
            self.db
                .prepare_cached("DELETE FROM insight WHERE asset=?")?
                .execute([id])?;
            self.obsolete(id)?;
        }
        Ok(())
    }
}

impl ReadTx<'_> {
    pub fn people_candidates(&self, scope: &str, limit: usize) -> Result<Vec<StoredAsset>> {
        let mut stmt=self.db.prepare_cached("SELECT a.pk FROM asset a JOIN scope s ON s.id=a.scope_id WHERE s.provider=? AND s.name=? AND a.eligible AND a.operate_blocks=0 AND NOT a.duplicate_in_scan ORDER BY a.native_id")?;
        let mut candidates = Vec::new();
        for pk in stmt.query_map(params![Provider::Immich as i64, scope], |r| {
            r.get::<_, i64>(0)
        })? {
            let asset = load(self.db, pk?)?;
            if !asset.is_offline
                && asset.immich_visibility == Some(crate::model::ImmichVisibility::Timeline)
            {
                candidates.push(asset);
                if candidates.len() >= limit {
                    break;
                }
            }
        }
        Ok(candidates)
    }
    pub fn index_page(&self, after: i64) -> Result<Vec<(i64, AssetKey)>> {
        self.db.prepare_cached("SELECT a.pk,s.provider,s.name,a.native_id FROM asset a JOIN scope s ON a.scope_id=s.id WHERE a.pk>? AND s.provider IN (?,?) AND a.eligible AND a.operate_blocks=0 AND NOT a.duplicate_in_scan AND NOT a.fingerprints_complete ORDER BY a.pk LIMIT 128")?.query_map(params![after,Provider::Apple as i64,Provider::Amazon as i64],|r|Ok((r.get(0)?,AssetKey{provider:provider(r.get(1)?)?,scope:r.get(2)?,asset_id:r.get(3)?})))?.collect::<rusqlite::Result<_>>().map_err(Into::into)
    }
}

impl crate::Catalog {
    /// Compare the complete readback under the writer lock. A revision,
    /// visibility or resource change takes the normal invalidating path.
    pub fn store_verified(
        &self,
        records: &[StoredAsset],
    ) -> std::result::Result<crate::Committed<()>, crate::CommitError> {
        self.write(|tx| {
            if let [record] = records
                && record.key.provider == Provider::Apple
                && let Some(pk) = lookup(tx.db, &record.key)?
            {
                let mut old = load(tx.db, pk)?;
                let changed = old.is_favorite != record.is_favorite;
                old.is_favorite = record.is_favorite;
                if changed && old == *record {
                    tx.touch_old(pk)?;
                    let digest = Sha256::digest(serde_json::to_vec(record)?);
                    let hash = i64::from_be_bytes(
                        digest[..8].try_into().map_err(|_| StoreError::Invalid)?,
                    );
                    tx.db.execute(
                        "UPDATE asset SET is_favorite=?,scan_hash=? WHERE pk=?",
                        params![record.is_favorite, hash, pk],
                    )?;
                    tx.changes.existing_assets = crate::ExistingAssets::FavoriteOnly;
                    return Ok(());
                }
            }
            for asset in records {
                let scope = tx.scope(asset.key.provider, &asset.key.scope)?;
                tx.upsert_assets(scope, std::slice::from_ref(asset), Upsert::Verified)?;
            }
            Ok(())
        })
    }
}

impl ReadTx<'_> {
    pub fn latest_apple_pk(&self, scope: &str) -> Result<i64> {
        self.db.query_row("SELECT coalesce(max(a.pk),0) FROM scope s JOIN asset a ON s.id=a.scope_id WHERE s.provider=? AND s.name=?", params![Provider::Apple as i64, scope], |r|r.get(0)).map_err(Into::into)
    }
    /// Native reads must never include held, hidden or ambiguous originals.
    pub fn pending_apple(
        &self,
        scope: &str,
        after: i64,
        through: i64,
    ) -> Result<Vec<(i64, AssetKey)>> {
        self.pending_page(scope, after, through, false)
    }
    pub fn automatic_page(
        &self,
        scope: &str,
        after: i64,
        through: i64,
    ) -> Result<Vec<(i64, AssetKey)>> {
        self.pending_page(scope, after, through, true)
    }
    fn pending_page(
        &self,
        scope: &str,
        after: i64,
        through: i64,
        automatic: bool,
    ) -> Result<Vec<(i64, AssetKey)>> {
        let mut query = self.db.prepare_cached(
            "SELECT a.pk,a.native_id FROM scope s JOIN asset a ON a.scope_id=s.id
             WHERE s.provider=? AND s.name=? AND a.pk>? AND a.pk<=? AND a.eligible AND a.photo_id IS NOT NULL
             AND a.operate_blocks=0 AND NOT a.duplicate_in_scan AND NOT a.fingerprints_complete
             AND a.apple_visibility=? AND a.inventory_complete AND NOT a.is_offline
             AND NOT EXISTS (SELECT 1 FROM fence f WHERE f.provider=s.provider
                 AND f.scope=s.name AND f.native_id=a.native_id)
             AND NOT EXISTS (SELECT 1 FROM kv WHERE key='apple.past.v1.'||a.pk)
             AND (NOT ?6 OR NOT EXISTS (SELECT 1 FROM kv k WHERE k.key='apple.shared.v1.'||a.pk
                 AND k.body=cast(a.scan_hash as text)))
             ORDER BY a.pk LIMIT 16",
        )?;
        query
            .query_map(
                params![
                    Provider::Apple as i64,
                    scope,
                    after,
                    through,
                    AppleVisibility::Visible as i64,
                    automatic
                ],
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
            )?
            .collect::<rusqlite::Result<_>>()
            .map_err(Into::into)
    }
}

impl WriteTx<'_> {
    /// Retain current catalog metadata. Only complete evidence for this exact
    /// revision and ordered resource manifest may fill in missing checksums.
    pub fn apply_apple_fingerprints(&mut self, record: &StoredAsset) -> Result<bool> {
        let key = &record.key;
        if key.provider != Provider::Apple
            || !record.content_visible()
            || record.originals().any(|r| !matches!(r.bytes, Some(1..)))
        {
            return Ok(false);
        }
        let Some(mut old) = self.read().asset(key)? else {
            return Ok(false);
        };
        if !old.content_visible() || old.fingerprints_complete() {
            return Ok(false);
        }
        preserve(record, &mut old);
        if !old.fingerprints_complete() {
            return Ok(false);
        }
        let scope = self.scope(key.provider, &key.scope)?;
        self.upsert_assets(scope, &[old], Upsert::Fingerprints)?;
        Ok(true)
    }
}

impl ReadTx<'_> {
    /// Reject ambiguous names before looking at visibility. Only the unique,
    /// eligible member may be used for a read. Videos have no grouping key.
    pub fn hint_member(
        &self,
        provider: Provider,
        scope: &str,
        part: &PhotoResource,
    ) -> Result<Option<StoredAsset>> {
        let predicate = if part.role == ResourceRole::Video {
            "r.name=?1"
        } else {
            "r.name_key=?1"
        };
        let name = if part.role == ResourceRole::Video {
            part.name.clone()
        } else {
            part.name.to_lowercase()
        };
        let mut query = self.db.prepare_cached(&format!(
            "SELECT a.pk,a.eligible AND a.photo_id IS NOT NULL AND a.operate_blocks=0 AND NOT a.duplicate_in_scan
                AND a.inventory_complete AND NOT a.is_offline
                AND NOT EXISTS(SELECT 1 FROM fence f WHERE f.provider=s.provider AND f.scope=s.name AND f.native_id=a.native_id)
             FROM asset_resource r JOIN asset a ON a.pk=r.asset_pk JOIN scope s ON s.id=a.scope_id
             WHERE {predicate} AND r.role=?2 AND s.provider=?3 AND s.name=?4 LIMIT 2"
        ))?;
        let mut rows = query.query(params![name, part.role as i64, provider as i64, scope])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let pk = row.get(0)?;
        if !row.get::<_, bool>(1)? || rows.next()?.is_some() {
            return Ok(None);
        }
        Ok(Some(load(self.db, pk)?))
    }
}
