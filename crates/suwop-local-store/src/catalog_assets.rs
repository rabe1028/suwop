use crate::{
    Result,
    catalog::asset_id,
    catalog_rows::{INVALID, invalid, io_error},
};
use rusqlite::{Connection, Statement, params};
use serde_json::Value;
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
};
use suwop_catalog::model::{AssetKey, StoredAsset};
use suwop_core::app::CatalogFixture;

type Link = (String, i64);
type Identity<'a> = (u8, &'a str, &'a str);

fn identity(key: &AssetKey) -> Identity<'_> {
    let AssetKey {
        provider,
        scope,
        asset_id,
    } = key;
    (*provider as u8, scope, asset_id)
}

#[derive(Default)]
pub(crate) struct Projection<'s> {
    visible: HashMap<Identity<'s>, (usize, &'s StoredAsset)>,
    pub(crate) ids: HashSet<String>,
    pub(crate) upserts: Vec<(usize, String, &'s str, Vec<u8>)>,
}
impl<'s> Projection<'s> {
    fn new(state: &'s CatalogFixture) -> Self {
        let mut result = Self::default();
        for (position, asset) in suwop_core::analysis::visible_assets(state).enumerate() {
            result
                .visible
                .entry(identity(&asset.key))
                .or_insert((position, asset))
                .1 = asset;
        }
        result
    }

    fn project<'r>(
        &mut self,
        asset: &'s StoredAsset,
        json: &[u8],
        known_id: Option<&'r str>,
        verify_existing: Option<&mut Statement<'_>>,
    ) -> Result<Option<Cow<'r, str>>> {
        let Some(&(position, winner)) = self.visible.get(&identity(&asset.key)) else {
            return Ok(None);
        };
        if !std::ptr::eq(winner, asset) {
            return Ok(None);
        }
        if let Some(id) = known_id {
            self.ids.insert(id.to_owned());
            return Ok(Some(Cow::Borrowed(id)));
        }
        let id = asset_id(asset)?;
        if let Some(query) = verify_existing {
            let matches = query
                .query_row(params![id, asset.revision, json], |row| {
                    row.get::<_, bool>(0)
                })
                .map_err(io_error)?;
            return Ok(matches.then_some(Cow::Owned(id)));
        }
        self.upserts
            .push((position, id.clone(), &asset.revision, json.to_vec()));
        self.ids.insert(id.clone());
        Ok(Some(Cow::Owned(id)))
    }
}

struct Entry<'s> {
    asset: &'s StoredAsset,
    prev: Link,
    seen: bool,
}

const SELECT: &str = "SELECT asset_key,occurrence,prev_key,prev_occurrence,json,projected_id
                       FROM snapshot_assets WHERE snapshot=?1";
const UPSERT: &str = "INSERT INTO snapshot_assets VALUES(?1,?2,?3,?4,?5,CAST(?6 AS TEXT),?7)
                      ON CONFLICT(snapshot,asset_key,occurrence) DO UPDATE SET
                      prev_key=excluded.prev_key,prev_occurrence=excluded.prev_occurrence,
                      json=excluded.json,projected_id=excluded.projected_id";

type AssetWrite = (String, i64, Link, Vec<u8>, Option<String>);

struct InventoryWriter<'db, 's> {
    select: Statement<'db>,
    put: Statement<'db>,
    delete: Statement<'db>,
    verify_existing: Option<Statement<'db>>,
    projection: Projection<'s>,
    buffer: Vec<u8>,
}
impl<'db, 's> InventoryWriter<'db, 's> {
    fn new(db: &'db Connection, state: &'s CatalogFixture, upgrading: bool) -> Result<Self> {
        Ok(Self {
            select: db.prepare(SELECT).map_err(io_error)?,
            put: db.prepare(UPSERT).map_err(io_error)?,
            delete: db.prepare("DELETE FROM snapshot_assets WHERE snapshot=?1 AND asset_key=?2 AND occurrence=?3").map_err(io_error)?,
            verify_existing: upgrading.then(|| db.prepare(
                "SELECT EXISTS(SELECT 1 FROM assets WHERE id=?1 AND revision=?2 AND json=CAST(?3 AS TEXT))"
            )).transpose().map_err(io_error)?,
            projection: Projection::new(state),
            buffer: Vec::new(),
        })
    }

    fn diff(&mut self, snapshot: i64, assets: &'s [StoredAsset]) -> Result<bool> {
        let mut desired: HashMap<String, Vec<Entry<'_>>> = HashMap::new();
        let mut prev = Link::default();
        for asset in assets {
            let key = serde_json::to_string(&asset.key).map_err(invalid)?;
            let entries = desired
                .entry(key.clone())
                .or_insert_with(|| Vec::with_capacity(1));
            let occurrence = i64::try_from(entries.len()).map_err(invalid)?;
            entries.push(Entry {
                asset,
                prev,
                seen: false,
            });
            prev = (key, occurrence);
        }
        let mut deleted = Vec::new();
        let mut writes: Vec<AssetWrite> = Vec::new();
        {
            let mut rows = self.select.query([snapshot]).map_err(io_error)?;
            while let Some(row) = rows.next().map_err(io_error)? {
                let key = row
                    .get_ref(0)
                    .map_err(io_error)?
                    .as_str()
                    .map_err(invalid)?;
                let occurrence: i64 = row.get(1).map_err(io_error)?;
                let index = usize::try_from(occurrence).map_err(invalid)?;
                let Some(entry) = desired
                    .get_mut(key)
                    .and_then(|entries| entries.get_mut(index))
                else {
                    deleted.push((key.to_owned(), occurrence));
                    continue;
                };
                entry.seen = true;
                self.buffer.clear();
                serde_json::to_writer(&mut self.buffer, entry.asset).map_err(invalid)?;
                let equal = row
                    .get_ref(4)
                    .map_err(io_error)?
                    .as_str()
                    .map_err(invalid)?
                    .as_bytes()
                    == self.buffer;
                let old_id = row
                    .get_ref(5)
                    .map_err(io_error)?
                    .as_str_or_null()
                    .map_err(invalid)?;
                let id = self.projection.project(
                    entry.asset,
                    &self.buffer,
                    old_id.filter(|_| equal),
                    self.verify_existing.as_mut(),
                )?;
                let prev_key = row
                    .get_ref(2)
                    .map_err(io_error)?
                    .as_str()
                    .map_err(invalid)?;
                let prev_occurrence: i64 = row.get(3).map_err(io_error)?;
                if !equal
                    || prev_key != entry.prev.0
                    || prev_occurrence != entry.prev.1
                    || old_id != id.as_deref()
                {
                    writes.push((
                        key.to_owned(),
                        occurrence,
                        entry.prev.clone(),
                        self.buffer.clone(),
                        id.map(Cow::into_owned),
                    ));
                }
            }
        }
        for (key, entries) in desired {
            for (occurrence, entry) in entries
                .into_iter()
                .enumerate()
                .filter(|(_, entry)| !entry.seen)
            {
                self.buffer.clear();
                serde_json::to_writer(&mut self.buffer, entry.asset).map_err(invalid)?;
                let id = self.projection.project(
                    entry.asset,
                    &self.buffer,
                    None,
                    self.verify_existing.as_mut(),
                )?;
                writes.push((
                    key.clone(),
                    i64::try_from(occurrence).map_err(invalid)?,
                    entry.prev,
                    self.buffer.clone(),
                    id.map(Cow::into_owned),
                ));
            }
        }
        self.apply(snapshot, deleted, writes)
    }

    fn apply(
        &mut self,
        snapshot: i64,
        deleted: Vec<Link>,
        writes: Vec<AssetWrite>,
    ) -> Result<bool> {
        let changed = !deleted.is_empty() || !writes.is_empty();
        for (key, occurrence) in deleted {
            self.delete
                .execute(params![snapshot, key, occurrence])
                .map_err(io_error)?;
        }
        for (key, occurrence, (prev, prev_occurrence), json, id) in writes {
            self.put
                .execute(params![
                    snapshot,
                    key,
                    occurrence,
                    prev,
                    prev_occurrence,
                    json,
                    id
                ])
                .map_err(io_error)?;
        }
        Ok(changed)
    }
}

pub(crate) fn write<'s>(
    db: &Connection,
    state: &'s CatalogFixture,
    upgrading: bool,
) -> Result<(bool, Projection<'s>)> {
    let mut writer = InventoryWriter::new(db, state, upgrading)?;
    let mut changed = false;
    for (slot, snapshot) in state.snapshots.iter().enumerate() {
        changed |= writer.diff(i64::try_from(slot).map_err(invalid)?, &snapshot.assets)?;
    }
    changed |= db
        .execute(
            "DELETE FROM snapshot_assets WHERE snapshot>=?1",
            [i64::try_from(state.snapshots.len()).map_err(invalid)?],
        )
        .map_err(io_error)?
        != 0;
    Ok((changed, writer.projection))
}

pub(crate) fn read(db: &Connection, snapshots: &mut [Value]) -> Result<()> {
    let mut select = db.prepare(SELECT).map_err(io_error)?;
    for (slot, snapshot) in snapshots.iter_mut().enumerate() {
        let object = snapshot.as_object_mut().ok_or(INVALID)?;
        let count = object
            .remove("assetCount")
            .and_then(|value| value.as_u64())
            .ok_or(INVALID)?;
        let mut ordered = HashMap::new();
        let mut rows = select
            .query([i64::try_from(slot).map_err(invalid)?])
            .map_err(io_error)?;
        while let Some(row) = rows.next().map_err(io_error)? {
            let key: Link = (row.get(0).map_err(io_error)?, row.get(1).map_err(io_error)?);
            let prev: Link = (row.get(2).map_err(io_error)?, row.get(3).map_err(io_error)?);
            let raw = row
                .get_ref(4)
                .map_err(io_error)?
                .as_str()
                .map_err(invalid)?;
            let asset: Value = serde_json::from_str(raw).map_err(invalid)?;
            if ordered.insert(prev, (key, asset)).is_some() {
                return Err(INVALID.into());
            }
        }
        let mut key = Link::default();
        let mut assets = Vec::with_capacity(ordered.len());
        while let Some((next, asset)) = ordered.remove(&key) {
            key = next;
            assets.push(asset);
        }
        if !ordered.is_empty() || assets.len() as u64 != count {
            return Err(INVALID.into());
        }
        object.insert("assets".into(), Value::Array(assets));
    }
    Ok(())
}
