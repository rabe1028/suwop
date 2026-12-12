use crate::Result;
use rusqlite::{Connection, params};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use suwop_catalog::model::{LibrarySnapshot, TransferReceipt};
use suwop_core::{
    albums::{AlbumSnapshot, StoredAlbum, StoredCollection},
    app::SavedLibrary,
    trash::TrashSnapshot,
};

pub(crate) const INVALID: &str = "Local catalog data is invalid";
pub(crate) fn invalid(_: impl std::fmt::Display) -> String {
    INVALID.into()
}
pub(crate) fn io_error(_: impl std::fmt::Display) -> String {
    "Local catalog could not be accessed".into()
}

const SNAPSHOTS: i64 = 0;
const RECEIPTS: i64 = 1;
const ALBUMS: i64 = 2;
const TRASH: i64 = 3;

pub(crate) fn journal(state: &SavedLibrary) -> Result<Vec<u8>> {
    let SavedLibrary {
        metadata_intent_holds,
        snapshots: _,
        receipts: _,
        albums: _,
        trash: _,
        external_imports,
        metadata_operations,
        immich_live_operations,
        immich_live_unstarted_closures,
        immich_live_legacy_reconciliations,
        amazon_connection,
        amazon_connections,
        immich_connections,
        connection_names,
        retired_credentials,
        amazon_uploads,
        immich_visibility_operations,
        protected_entries,
        apple_visibility_operations,
        edit_clipboard,
        pending_edit_pastes,
        schema_version,
        apple_scope,
        connection,
        pending_uploads,
        upload_intents,
        pending_trash,
        pending_apple_trash,
    } = state;
    serde_json::to_vec(&SavedLibrary {
        metadata_intent_holds: metadata_intent_holds.clone(),
        snapshots: Vec::new(),
        receipts: Vec::new(),
        albums: Vec::new(),
        trash: None,
        external_imports: external_imports.clone(),
        metadata_operations: metadata_operations.clone(),
        immich_live_operations: immich_live_operations.clone(),
        immich_live_unstarted_closures: immich_live_unstarted_closures.clone(),
        immich_live_legacy_reconciliations: immich_live_legacy_reconciliations.clone(),
        amazon_connection: amazon_connection.clone(),
        amazon_connections: amazon_connections.clone(),
        immich_connections: immich_connections.clone(),
        connection_names: connection_names.clone(),
        retired_credentials: retired_credentials.clone(),
        amazon_uploads: amazon_uploads.clone(),
        immich_visibility_operations: immich_visibility_operations.clone(),
        protected_entries: protected_entries.clone(),
        apple_visibility_operations: apple_visibility_operations.clone(),
        edit_clipboard: edit_clipboard.clone(),
        pending_edit_pastes: pending_edit_pastes.clone(),
        schema_version: *schema_version,
        apple_scope: apple_scope.clone(),
        connection: connection.clone(),
        pending_uploads: pending_uploads.clone(),
        upload_intents: upload_intents.clone(),
        pending_trash: pending_trash.clone(),
        pending_apple_trash: pending_apple_trash.clone(),
    })
    .map_err(invalid)
}

type Key = [i64; 5];
const SELECT: &str = "SELECT section,outer_slot,branch,inner_slot,item_slot,json FROM catalog_rows ORDER BY section,outer_slot,branch,inner_slot,item_slot";

fn key(row: &rusqlite::Row<'_>) -> rusqlite::Result<Key> {
    Ok([
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
    ])
}
fn text<'r>(row: &'r rusqlite::Row<'_>) -> Result<&'r str> {
    row.get_ref(5).map_err(io_error)?.as_str().map_err(invalid)
}

struct Diff<'a> {
    old: rusqlite::Rows<'a>,
    key: Option<Key>,
    deletes: Vec<Key>,
    writes: Vec<(Key, Vec<u8>)>,
    buffer: Vec<u8>,
    old_bytes: Vec<u8>,
}
impl Diff<'_> {
    fn advance(&mut self) -> Result<()> {
        self.key = if let Some(row) = self.old.next().map_err(io_error)? {
            self.old_bytes.clear();
            self.old_bytes.extend_from_slice(text(row)?.as_bytes());
            Some(key(row).map_err(io_error)?)
        } else {
            None
        };
        Ok(())
    }
    fn record(&mut self, key: Key, value: &impl Serialize) -> Result<()> {
        while let Some(old) = self.key.filter(|old| *old < key) {
            self.deletes.push(old);
            self.advance()?;
        }
        self.buffer.clear();
        serde_json::to_writer(&mut self.buffer, value).map_err(invalid)?;
        if self.key != Some(key) || self.old_bytes != self.buffer {
            self.writes.push((key, self.buffer.clone()));
        }
        if self.key == Some(key) {
            self.advance()?;
        }
        Ok(())
    }
    fn list<T: Serialize>(
        &mut self,
        mut key: Key,
        values: impl IntoIterator<Item = T>,
    ) -> Result<()> {
        for value in values {
            key[4] += 1;
            self.record(key, &value)?;
        }
        Ok(())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SnapshotHeader {
    #[serde(flatten)]
    snapshot: LibrarySnapshot,
    asset_count: usize,
}

fn encode(diff: &mut Diff<'_>, state: &SavedLibrary) -> Result<()> {
    for (outer, snapshot) in state.snapshots.iter().enumerate() {
        let outer = i64::try_from(outer).map_err(invalid)?;
        let LibrarySnapshot {
            provider,
            scope,
            assets,
            access,
            scanned_at,
        } = snapshot;
        diff.record(
            [SNAPSHOTS, outer, 0, 0, 0],
            &SnapshotHeader {
                snapshot: LibrarySnapshot {
                    provider: *provider,
                    scope: scope.clone(),
                    assets: Vec::new(),
                    access: *access,
                    scanned_at: *scanned_at,
                },
                asset_count: assets.len(),
            },
        )?;
    }
    for (outer, receipt) in state.receipts.iter().enumerate() {
        let outer = i64::try_from(outer).map_err(invalid)?;
        let TransferReceipt {
            id,
            created_at,
            phase,
            intent,
            source,
            destination,
            destination_provider,
            destination_scope,
            signatures,
        } = receipt;
        diff.record(
            [RECEIPTS, outer, 0, 0, 0],
            &TransferReceipt {
                id: id.clone(),
                created_at: *created_at,
                phase: *phase,
                intent: *intent,
                source: Vec::new(),
                destination: Vec::new(),
                destination_provider: *destination_provider,
                destination_scope: destination_scope.clone(),
                signatures: BTreeSet::new(),
            },
        )?;
        diff.list([RECEIPTS, outer, 1, 0, 0], source)?;
        diff.list([RECEIPTS, outer, 2, 0, 0], destination)?;
        diff.list([RECEIPTS, outer, 3, 0, 0], signatures)?;
    }
    encode_albums(diff, &state.albums)?;
    if let Some(trash) = &state.trash {
        let TrashSnapshot {
            scope,
            items,
            verified,
        } = trash;
        diff.record(
            [TRASH, 0, 0, 0, 0],
            &TrashSnapshot {
                scope: scope.clone(),
                items: Vec::new(),
                verified: *verified,
            },
        )?;
        diff.list([TRASH, 0, 0, 0, 0], items)?;
    }
    Ok(())
}

fn encode_albums(diff: &mut Diff<'_>, snapshots: &[AlbumSnapshot]) -> Result<()> {
    for (outer, snapshot) in snapshots.iter().enumerate() {
        let outer = i64::try_from(outer).map_err(invalid)?;
        let AlbumSnapshot {
            provider,
            scope,
            albums,
            access,
            collections,
        } = snapshot;
        diff.record(
            [ALBUMS, outer, 0, 0, 0],
            &AlbumSnapshot {
                provider: *provider,
                scope: scope.clone(),
                albums: Vec::new(),
                access: *access,
                collections: Vec::new(),
            },
        )?;
        for (inner, album) in albums.iter().enumerate() {
            let inner = i64::try_from(inner).map_err(invalid)?;
            let StoredAlbum {
                key,
                title,
                members,
                permissions,
            } = album;
            diff.record(
                [ALBUMS, outer, 1, inner, 0],
                &StoredAlbum {
                    key: key.clone(),
                    title: title.clone(),
                    members: Vec::new(),
                    permissions: permissions.clone(),
                },
            )?;
            diff.list([ALBUMS, outer, 1, inner, 0], members)?;
        }
        for (inner, collection) in collections.iter().enumerate() {
            let inner = i64::try_from(inner).map_err(invalid)?;
            let StoredCollection {
                key,
                title,
                kind,
                parent,
                children,
                abilities,
                date_order,
                explanation,
                external_url,
            } = collection;
            diff.record(
                [ALBUMS, outer, 2, inner, 0],
                &StoredCollection {
                    key: key.clone(),
                    title: title.clone(),
                    kind: *kind,
                    parent: parent.clone(),
                    children: Vec::new(),
                    abilities: abilities.clone(),
                    date_order: *date_order,
                    explanation: explanation.clone(),
                    external_url: external_url.clone(),
                },
            )?;
            diff.list([ALBUMS, outer, 2, inner, 0], children)?;
        }
    }
    Ok(())
}

pub(crate) fn write(db: &Connection, state: &SavedLibrary) -> Result<bool> {
    let (deletes, writes) = {
        let mut select = db.prepare(SELECT).map_err(io_error)?;
        let mut diff = Diff {
            old: select.query([]).map_err(io_error)?,
            key: None,
            deletes: Vec::new(),
            writes: Vec::new(),
            buffer: Vec::new(),
            old_bytes: Vec::new(),
        };
        diff.advance()?;
        encode(&mut diff, state)?;
        while let Some(old) = diff.key {
            diff.deletes.push(old);
            diff.advance()?;
        }
        (diff.deletes, diff.writes)
    };
    let snapshots_changed = deletes
        .iter()
        .chain(writes.iter().map(|(key, _)| key))
        .any(|k| k[0] == SNAPSHOTS);
    if !deletes.is_empty() {
        let mut delete = db.prepare(
            "DELETE FROM catalog_rows WHERE (section,outer_slot,branch,inner_slot,item_slot)=(?1,?2,?3,?4,?5)"
        ).map_err(io_error)?;
        for key in deletes {
            delete.execute(key).map_err(io_error)?;
        }
    }
    if !writes.is_empty() {
        let mut put = db.prepare(
            "INSERT INTO catalog_rows VALUES(?1,?2,?3,?4,?5,CAST(?6 AS TEXT))
             ON CONFLICT(section,outer_slot,branch,inner_slot,item_slot) DO UPDATE SET json=excluded.json"
        ).map_err(io_error)?;
        for ([section, outer, branch, inner, item], json) in writes {
            put.execute(params![section, outer, branch, inner, item, json])
                .map_err(io_error)?;
        }
    }
    Ok(snapshots_changed)
}

fn append(array: &mut Value, slot: usize, value: Value) -> Result<()> {
    let array = array.as_array_mut().ok_or(INVALID)?;
    if array.len() != slot {
        return Err(INVALID.into());
    }
    array.push(value);
    Ok(())
}

fn at<'a>(array: &'a mut Value, slot: usize, field: &str) -> Result<&'a mut Value> {
    array
        .get_mut(slot)
        .and_then(|row| row.get_mut(field))
        .ok_or_else(|| INVALID.into())
}

fn require_empty_arrays(value: &Value, fields: &[&str]) -> Result<()> {
    if fields.iter().all(|field| {
        value
            .get(*field)
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty)
    }) {
        Ok(())
    } else {
        Err(INVALID.into())
    }
}

pub(crate) fn read(db: &Connection, journal: &str) -> Result<SavedLibrary> {
    let mut raw: Value = serde_json::from_str(journal).map_err(invalid)?;
    require_empty_arrays(&raw, &["snapshots", "receipts", "albums"])?;
    if !raw.get("trash").is_some_and(Value::is_null) {
        return Err(INVALID.into());
    }
    let mut snapshots = json!([]);
    let mut receipts = json!([]);
    let mut albums = json!([]);
    let mut trash = Value::Null;
    let mut select = db.prepare(SELECT).map_err(io_error)?;
    let mut rows = select.query([]).map_err(io_error)?;
    while let Some(row) = rows.next().map_err(io_error)? {
        let [section, outer, branch, inner, item] = key(row).map_err(io_error)?;
        let value = serde_json::from_str(text(row)?).map_err(invalid)?;
        let outer = usize::try_from(outer).map_err(invalid)?;
        let inner = usize::try_from(inner).map_err(invalid)?;
        let item = usize::try_from(item).map_err(invalid)?;
        match (section, branch, inner, item) {
            (SNAPSHOTS, 0, 0, 0) => {
                require_empty_arrays(&value, &["assets"])?;
                append(&mut snapshots, outer, value)?;
            }
            (RECEIPTS, 0, 0, 0) => {
                require_empty_arrays(&value, &["source", "destination", "signatures"])?;
                append(&mut receipts, outer, value)?;
            }
            (RECEIPTS, branch @ 1..=3, 0, n) if n != 0 => {
                let field = match branch {
                    1 => "source",
                    2 => "destination",
                    _ => "signatures",
                };
                append(at(&mut receipts, outer, field)?, n - 1, value)?;
            }
            (ALBUMS, 0, 0, 0) => {
                require_empty_arrays(&value, &["albums", "collections"])?;
                append(&mut albums, outer, value)?;
            }
            (ALBUMS, branch @ 1..=2, inner, n) => {
                let (group, field) = if branch == 1 {
                    ("albums", "members")
                } else {
                    ("collections", "children")
                };
                let array = at(&mut albums, outer, group)?;
                if n == 0 {
                    require_empty_arrays(&value, &[field])?;
                    append(array, inner, value)?;
                } else {
                    append(at(array, inner, field)?, n - 1, value)?;
                }
            }
            (TRASH, 0, 0, 0) if outer == 0 => {
                require_empty_arrays(&value, &["items"])?;
                trash = value;
            }
            (TRASH, 0, 0, n) if outer == 0 => {
                append(trash.get_mut("items").ok_or(INVALID)?, n - 1, value)?;
            }
            _ => return Err(INVALID.into()),
        }
    }
    crate::catalog_assets::read(db, snapshots.as_array_mut().ok_or(INVALID)?)?;
    for (field, value) in [
        ("snapshots", snapshots),
        ("receipts", receipts),
        ("albums", albums),
        ("trash", trash),
    ] {
        *raw.get_mut(field).ok_or(INVALID)? = value;
    }
    suwop_core::workflow::migrate(raw)
}
