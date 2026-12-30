use crate::{
    PhotoId, ReadTx, Result, StoreError, WriteTx, assets, facets,
    facts::{Facts, TextField, searched_line},
    model::{
        AssetKey, LibrarySnapshot, Presence, Provider, ResourceRole, ScanAccess, StoredAsset,
        TransferReceipt, normalize_sha1,
    },
    unify,
};
use chrono::{DateTime, Datelike, Utc};
use chrono_tz::Tz;
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum PresenceClass {
    Offline,
    Merged,
    MultiScope,
    MultiScopeConsistent,
    AmazonOnly,
    AmazonMixed,
    AmazonConsistent,
    Pair,
    PairConsistent,
    AppleSolo,
    AppleComplete,
    ImmichSolo,
    ImmichComplete,
}
#[derive(Debug, Default)]
pub struct ScopeFlags {
    pub current: u64,
    pub indexed: u64,
    pub providers: [u64; 3],
}
impl ReadTx<'_> {
    /// Session masks use the persisted bit of each scope.
    pub fn scope_flags(&self, current: u64, full: u64) -> Result<ScopeFlags> {
        let mut flags = ScopeFlags::default();
        let mut stmt = self
            .db
            .prepare_cached("SELECT provider,bit,incomplete_assets,scanned_at FROM scope")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let bit = 1u64 << row.get::<_, u32>(1)?;
            flags.providers[usize::from(row.get::<_, u8>(0)?)] |= bit;
            if row.get::<_, Option<f64>>(3)?.is_some() {
                flags.current |= bit & current;
                if row.get::<_, i64>(2)? == 0 {
                    flags.indexed |= bit & full & current;
                }
            }
        }
        Ok(flags)
    }
}
#[must_use]
pub fn presence(class: PresenceClass, mask: u64, flags: &ScopeFlags) -> Presence {
    use PresenceClass as C;
    let [apple, immich, amazon] = flags.providers;
    let current = |bits| bits != 0 && flags.current & bits == bits;
    let indexed = |bits| flags.indexed & bits == bits;
    match class {
        C::MultiScopeConsistent if current(mask) => Presence::Multiple,
        C::AmazonOnly if current(amazon) => Presence::Amazon,
        C::AmazonConsistent if flags.providers.iter().all(|&p| p & mask == 0 || current(p)) => {
            Presence::Multiple
        }
        C::PairConsistent if current(apple) && current(immich) => Presence::Both,
        C::Pair if current(apple) && current(immich) => Presence::Partial,
        C::AppleComplete if current(apple) && immich != 0 && indexed(immich | amazon) => {
            Presence::AppleOnly
        }
        C::ImmichComplete if current(immich) && apple != 0 && indexed(apple | amazon) => {
            Presence::ImmichOnly
        }
        _ => Presence::Unverified,
    }
}
pub(crate) fn class(group: &[StoredAsset], merged: bool) -> PresenceClass {
    use PresenceClass as C;
    if merged {
        return C::Merged;
    }
    if group.iter().any(|a| a.is_offline) {
        return C::Offline;
    }
    let complete = group.iter().all(StoredAsset::fingerprints_complete);
    let mut inventories = BTreeMap::new();
    let mut providers = BTreeSet::new();
    for a in group {
        providers.insert(a.key.provider);
        let counts = inventories
            .entry((a.key.provider, &a.key.scope))
            .or_insert_with(BTreeMap::new);
        for hash in a
            .originals()
            .filter_map(|r| normalize_sha1(r.sha1.as_deref()))
        {
            *counts.entry(hash).or_insert(0usize) += 1;
        }
    }
    let consistent = complete
        && inventories
            .values()
            .all(|v| Some(v) == inventories.values().next());
    if inventories.len() > providers.len() {
        if consistent {
            C::MultiScopeConsistent
        } else {
            C::MultiScope
        }
    } else if providers.contains(&Provider::Amazon) {
        if providers.len() == 1 {
            C::AmazonOnly
        } else if consistent {
            C::AmazonConsistent
        } else {
            C::AmazonMixed
        }
    } else if providers.len() == 2 {
        if consistent {
            C::PairConsistent
        } else {
            C::Pair
        }
    } else if providers.contains(&Provider::Apple) {
        if complete {
            C::AppleComplete
        } else {
            C::AppleSolo
        }
    } else if complete {
        C::ImmichComplete
    } else {
        C::ImmichSolo
    }
}

#[derive(Debug, Default)]
pub(crate) struct Dirty {
    pub(crate) touched: BTreeSet<i64>,
    just_read: BTreeSet<i64>,
    candidates: BTreeSet<i64>,
    old: BTreeSet<i64>,
    receipts: BTreeSet<String>,
}
const NAME_EDGE: &str = "SELECT b.asset_pk
             FROM asset_resource a
             JOIN asset_resource b ON b.name_key=a.name_key
             AND b.instant_bits=a.instant_bits
             AND b.role=a.role
             WHERE a.asset_pk=?1
             AND a.name_key IS NOT NULL";
impl Dirty {
    /// What is known about a photo was replaced, but not the photo itself.
    pub(crate) fn learned(&mut self, pk: i64) {
        self.touched.insert(pk);
        self.just_read.insert(pk);
    }
    fn expand(&mut self, db: &Connection, pk: i64) -> Result<()> {
        for query in [
            "SELECT b.asset_pk
             FROM asset_resource a
             JOIN asset_resource b ON b.sha1=a.sha1
             WHERE a.asset_pk=?1
             AND a.role<>4
             AND b.role<>4
             AND a.sha1 IS NOT NULL",
            NAME_EDGE,
            "SELECT b.pk
             FROM asset a
             JOIN asset b ON b.scope_id=a.scope_id
             AND b.stack_id=a.stack_id
             WHERE a.pk=?1
             AND a.stack_id IS NOT NULL",
        ] {
            for id in db
                .prepare_cached(query)?
                .query_map([pk], |r| r.get::<_, i64>(0))?
            {
                self.candidates.insert(id?);
            }
        }
        for id in db
            .prepare_cached(
                "SELECT m.receipt_id
             FROM asset a
             JOIN scope s ON a.scope_id=s.id
             JOIN receipt_member m ON m.provider=s.provider
             AND m.scope=s.name
             AND m.native_id=a.native_id
             WHERE a.pk=?",
            )?
            .query_map([pk], |r| r.get::<_, String>(0))?
        {
            let id = id?;
            if self.receipts.insert(id.clone()) {
                self.receipt_members(db, &id)?;
            }
        }
        if let Some(id) = db
            .prepare_cached("SELECT photo_id FROM asset WHERE pk=?")?
            .query_row([pk], |r| r.get::<_, Option<i64>>(0))
            .optional()?
            .flatten()
            && self.old.insert(id)
        {
            for other in db
                .prepare_cached("SELECT pk FROM asset WHERE photo_id=?")?
                .query_map([id], |r| r.get::<_, i64>(0))?
            {
                self.candidates.insert(other?);
            }
        }
        Ok(())
    }
    pub(crate) fn receipt_members(&mut self, db: &Connection, id: &str) -> Result<()> {
        for pk in db
            .prepare_cached(
                "SELECT a.pk
             FROM receipt_member m
             JOIN scope s ON s.provider=m.provider
             AND s.name=m.scope
             JOIN asset a ON a.scope_id=s.id
             AND a.native_id=m.native_id
             WHERE m.receipt_id=?",
            )?
            .query_map([id], |r| r.get::<_, i64>(0))?
        {
            self.candidates.insert(pk?);
        }
        Ok(())
    }
    fn close(&mut self, db: &Connection) -> Result<BTreeSet<i64>> {
        let mut seen = std::mem::take(&mut self.touched);
        for &pk in &seen {
            self.expand(db, pk)?;
        }
        while let Some(pk) = self.candidates.pop_first() {
            if !seen.contains(&pk)
                && db
                    .prepare_cached("SELECT eligible FROM asset WHERE pk=?")?
                    .query_row([pk], |r| r.get(0))
                    .optional()?
                    .unwrap_or(false)
            {
                seen.insert(pk);
                self.expand(db, pk)?;
            }
        }
        Ok(seen)
    }
}
#[derive(Debug, Default)]
pub(crate) struct Inventory {
    preferred: BTreeSet<i64>,
    pub(crate) snapshots: BTreeMap<(Provider, String), LibrarySnapshot>,
    pub(crate) keys: BTreeMap<AssetKey, (i64, i64, Facts)>,
    pub(crate) receipts: Vec<TransferReceipt>,
}
impl Inventory {
    pub(crate) fn add(&mut self, db: &Connection, pk: i64) -> Result<()> {
        let Some((bit, preferred)) = db
            .prepare_cached(
                "SELECT s.bit, EXISTS(SELECT 1
             FROM preview_preference WHERE asset_pk=a.pk) FROM asset a
             JOIN scope s ON s.id=a.scope_id WHERE a.pk=? AND a.eligible",
            )?
            .query_row([pk], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, bool>(1)?)))
            .optional()?
        else {
            return Ok(());
        };
        if preferred {
            self.preferred.insert(pk);
        }
        let a = assets::load(db, pk)?;
        self.keys
            .insert(a.key.clone(), (pk, 1i64 << bit, Facts::load(db, pk)?));
        self.snapshots
            .entry((a.key.provider, a.key.scope.clone()))
            .or_insert_with(|| LibrarySnapshot {
                provider: a.key.provider,
                scope: a.key.scope.clone(),
                access: ScanAccess::Full,
                scanned_at: None,
                assets: vec![],
            })
            .assets
            .push(a);
        Ok(())
    }
    fn duplicate_signatures(&self) -> BTreeMap<i64, Vec<u8>> {
        let mut first = BTreeMap::new();
        let mut duplicates = BTreeMap::new();
        for a in self.snapshots.values().flat_map(|s| &s.assets) {
            if let Some(signature) = assets::signature(a) {
                let pk = self.keys[&a.key].0;
                if let Some(other) = first.insert(signature.clone(), pk) {
                    duplicates.insert(other, signature.clone());
                    duplicates.insert(pk, signature);
                }
            }
        }
        duplicates
    }
    pub(crate) fn rows(mut self, zone: Tz) -> Vec<Photo> {
        let snapshots = std::mem::take(&mut self.snapshots)
            .into_values()
            .collect::<Vec<_>>();
        let mut photos = unify::grouped(&snapshots, &self.receipts)
            .into_iter()
            .map(|(g, merged)| self.photo(&g.assets, merged, zone))
            .collect::<Vec<_>>();
        photos.sort_unstable_by_key(|photo| photo.id);
        photos
    }
    pub(crate) fn photo(&self, group: &[StoredAsset], merged: bool, zone: Tz) -> Photo {
        let preview = group
            .iter()
            .min_by_key(|a| {
                (
                    !self.preferred.contains(&self.keys[&a.key].0),
                    std::cmp::Reverse(a.originals().count()),
                    a.key.provider != Provider::Apple,
                    a.immich_stack_membership
                        .as_ref()
                        .is_some_and(|s| s.primary_asset_id != a.key.asset_id),
                )
            })
            .unwrap_or(&group[0]);
        let sort = preview.captured_at.filter(|v| v.is_finite());
        let mut photo = Photo {
            id: i64::MAX,
            members: vec![],
            ungated: 0,
            mask: 0,
            class: class(group, merged) as i64,
            preview: self.keys[&preview.key].0,
            sort,
            day: sort.and_then(|s| day(s, zone)),
            name: group[0].name.to_lowercase(),
            flags: 0,
            ungated_flags: 0,
            playback: 0,
            added: None,
            ungated_added: None,
            text: String::new(),
            ungated_text: None,
            contents: None,
            ungated_contents: None,
        };
        let mut ungated = String::new();
        let (mut contents, mut ungated_contents) = (String::new(), String::new());
        for a in group {
            let (pk, bit, facts) = &self.keys[&a.key];
            photo.id = photo.id.min(*pk);
            photo.members.push(*pk);
            photo.mask |= bit;
            let (flags, playback) = media(a);
            let flags = flags | facts.flags();
            photo.flags |= flags;
            photo.added = earliest(photo.added, facts.added());
            photo.playback = photo.playback.max(playback);
            let mut terms = vec![a.name.as_str()];
            for name in a.resources.iter().map(|r| r.name.as_str()) {
                if !terms.contains(&name) {
                    terms.push(name);
                }
            }
            let text = searched_line(TextField::Name, terms) + &facts.text();
            photo.text.push_str(&text);
            let found = facts.contents();
            contents.push_str(&found);
            if a.key.provider != Provider::Apple {
                photo.ungated += 1;
                photo.ungated_flags |= flags;
                photo.ungated_added = earliest(photo.ungated_added, facts.added());
                ungated.push_str(&text);
                ungated_contents.push_str(&found);
            }
        }
        photo.ungated_text = (ungated != photo.text).then_some(ungated);
        photo.ungated_contents = (ungated_contents != contents).then_some(ungated_contents);
        photo.contents = (!contents.is_empty()).then_some(contents);
        photo.members.sort_unstable();
        photo
    }
}
#[allow(clippy::cast_possible_truncation)]
pub(crate) fn day(s: f64, zone: Tz) -> Option<i64> {
    let date = DateTime::<Utc>::from_timestamp(s.floor() as i64, 0)?.with_timezone(&zone);
    Some(i64::from(date.year()) * 10000 + i64::from(date.month() * 100 + date.day()))
}
fn earliest(known: Option<f64>, other: Option<f64>) -> Option<f64> {
    known.into_iter().chain(other).reduce(f64::min)
}
fn media(a: &StoredAsset) -> (i64, i64) {
    let mut flags = i64::from(a.is_favorite) | (i64::from(!a.deletion_blockers.is_empty()) * 16);
    let mut counts = [0usize; 5];
    for r in &a.resources {
        counts[r.role as usize] += 1;
        flags |= match r.role {
            ResourceRole::Video => 2,
            ResourceRole::LiveVideo => 4,
            ResourceRole::RawImage => 8,
            _ => 0,
        };
    }
    let playback = match counts {
        [1, _, 0, 1, _] => 2,
        [_, _, 1, 0, _] => 1,
        _ => 0,
    };
    (flags, playback)
}
#[derive(Debug, PartialEq)]
pub(crate) struct Photo {
    pub(crate) id: i64,
    pub(crate) members: Vec<i64>,
    pub(crate) ungated: usize,
    pub(crate) mask: i64,
    pub(crate) class: i64,
    pub(crate) preview: i64,
    pub(crate) sort: Option<f64>,
    pub(crate) day: Option<i64>,
    pub(crate) name: String,
    pub(crate) flags: i64,
    pub(crate) ungated_flags: i64,
    pub(crate) playback: i64,
    pub(crate) added: Option<f64>,
    pub(crate) ungated_added: Option<f64>,
    pub(crate) text: String,
    pub(crate) ungated_text: Option<String>,
    pub(crate) contents: Option<String>,
    pub(crate) ungated_contents: Option<String>,
}
/// Absent until the photos of a library have been dated in the zone of the device.
pub(crate) const ZONE: &str = "timeline.zone";
pub(crate) fn zone(db: &Connection) -> Result<Tz> {
    let name: Option<String> = db
        .prepare_cached("SELECT json_extract(body,'$') FROM kv WHERE key=?")?
        .query_row([ZONE], |r| r.get(0))
        .optional()?;
    name.map_or(Ok(chrono_tz::UTC), |s| {
        s.parse().map_err(|_| StoreError::Invalid)
    })
}
impl WriteTx<'_> {
    pub(crate) fn date_photos(&mut self, zone: Tz) -> Result<()> {
        const PAGE: usize = 4096;
        self.db
            .prepare_cached("INSERT OR REPLACE INTO kv(key,body) VALUES(?,?)")?
            .execute(params![ZONE, serde_json::to_string(zone.name())?])?;
        let mut after = 0;
        loop {
            let photos = self
                .db
                .prepare_cached(
                    "SELECT id,sort_instant,local_day FROM photo WHERE id>? ORDER BY id LIMIT ?",
                )?
                .query_map(params![after, PAGE.cast_signed()], |r| {
                    Ok((r.get(0)?, r.get::<_, Option<f64>>(1)?, r.get(2)?))
                })?
                .collect::<rusqlite::Result<Vec<(i64, _, Option<i64>)>>>()?;
            let mut update = self
                .db
                .prepare_cached("UPDATE photo SET local_day=? WHERE id=?")?;
            for &(id, instant, previous) in &photos {
                let day = instant.and_then(|instant| day(instant, zone));
                if day != previous {
                    self.changes.layout = true;
                    update.execute(params![day, id])?;
                }
            }
            match photos.last() {
                Some(&(id, ..)) => after = id,
                None => return Ok(()),
            }
        }
    }
    pub(crate) fn touch_old(&mut self, pk: i64) -> Result<()> {
        self.changes.existing_assets = crate::ExistingAssets::Modified;
        self.dirty.touched.insert(pk);
        self.dirty.expand(self.db, pk)
    }
    fn repair_inventory(&self, ids: &BTreeSet<i64>) -> Result<Inventory> {
        let mut inventory = Inventory::default();
        for &pk in ids {
            inventory.add(self.db, pk)?;
            self.db
                .prepare_cached("UPDATE asset SET photo_id=NULL, content_signature=NULL WHERE pk=? AND NOT eligible")?
                .execute([pk])?;
            self.db
                .prepare_cached(
                    "DELETE FROM selection
             WHERE asset_pk=?1
             AND EXISTS(SELECT 1
             FROM asset
             WHERE pk=?1
             AND NOT eligible)",
                )?
                .execute([pk])?;
        }
        let mut wanted = ids
            .iter()
            .map(|&pk| (pk, vec![]))
            .collect::<BTreeMap<_, _>>();
        for (pk, _, facts) in inventory.keys.values() {
            wanted.insert(*pk, facts.facets());
        }
        for (pk, facets) in wanted {
            facets::put(self.db, pk, &facets, self.dirty.just_read.contains(&pk))?;
        }
        for id in &self.dirty.receipts {
            let body: String = self
                .db
                .prepare_cached("SELECT body FROM receipt WHERE id=?")?
                .query_row([id], |r| r.get(0))?;
            inventory.receipts.push(serde_json::from_str(&body)?);
        }
        Ok(inventory)
    }
    pub(crate) fn repair(&mut self) -> Result<usize> {
        let ids = self.dirty.close(self.db)?;
        if ids.is_empty() && self.dirty.old.is_empty() {
            return Ok(0);
        }
        let selected: bool = self
            .db
            .prepare_cached("SELECT EXISTS(SELECT 1 FROM selection)")?
            .query_row([], |r| r.get(0))?;
        let inventory = self.repair_inventory(&ids)?;
        let signatures = inventory.duplicate_signatures();
        let mut previous = BTreeMap::new();
        for &id in &self.dirty.old {
            let keys = self
                .db
                .prepare_cached(
                    "SELECT sort_instant,sort_name,scope_mask,ungated_members,flags,ungated_flags,
                     added,ungated_added
                 FROM photo WHERE id=?",
                )?
                .query_row([id], |r| {
                    Ok((
                        r.get::<_, Option<f64>>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, isize>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, i64>(5)?,
                        (r.get(6)?, r.get(7)?),
                    ))
                })?;
            previous.insert(id, keys);
            self.db
                .prepare_cached("DELETE FROM photo WHERE id=?")?
                .execute([id])?;
            self.changes.photos.insert(PhotoId(id));
        }
        for p in inventory.rows(zone(self.db)?) {
            self.changes.layout |= previous.remove(&p.id).is_none_or(
                |(date, name, mask, count, flags, ungated, added)| {
                    self.changes.added_writes += u32::from(added != (p.added, p.ungated_added));
                    let changed = (flags ^ p.flags) | (ungated ^ p.ungated_flags);
                    self.changes.flags_changed |= u32::try_from(changed).unwrap_or(u32::MAX);
                    date != p.sort
                        || name != p.name
                        || mask != p.mask
                        || count != p.ungated.cast_signed()
                },
            );
            self.db
                .prepare_cached("INSERT INTO photo VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)")?
                .execute(params![
                    p.id,
                    p.members.len().cast_signed(),
                    p.ungated.cast_signed(),
                    p.mask,
                    p.class,
                    p.preview,
                    p.sort,
                    p.day,
                    p.name,
                    p.flags,
                    p.ungated_flags,
                    p.playback,
                    p.added,
                    p.ungated_added
                ])?;
            self.db
                .prepare_cached("INSERT INTO photo_text VALUES(?,?,?,?,?)")?
                .execute(params![
                    p.id,
                    p.text,
                    p.ungated_text,
                    p.contents,
                    p.ungated_contents
                ])?;
            for pk in p.members {
                self.db
                    .prepare_cached(
                        "UPDATE asset SET photo_id=?1, content_signature=?2 WHERE pk=?3
                         AND (photo_id IS NOT ?1 OR content_signature IS NOT ?2)",
                    )?
                    .execute(params![p.id, signatures.get(&pk), pk])?;
            }
            if selected {
                self.reconcile(PhotoId(p.id))?;
            }
            self.changes.photos.insert(PhotoId(p.id));
        }
        self.changes.layout |= !previous.is_empty();
        if self.changes.photos.len() > 256 {
            self.changes.overflow = true;
            self.changes.photos.clear();
        }
        Ok(ids.len())
    }
}
