use crate::{input_limits, value_envelope};
use std::{
    collections::BTreeMap,
    ffi::{CStr, c_char},
    panic::catch_unwind,
    path::Path,
    sync::{Arc, LazyLock, Mutex, RwLock},
};
use suwop_core::{
    query::{
        AlbumMembers, Albums, AssetRecord, Catalog, CollectionPage, DateSections, GalleryLayout,
        GalleryPage, ImportReadback, JournalPage, LibrarySummary, OrganizationDuplicates,
        OrganizationPlaces, OrganizationRecollections, OrganizationRecords, PhotoDetail,
        PhotoTiles, PositionOf, ReceiptDetail, Receipts, SearchOutline, SelectionSummary,
        SemanticHits, StoreError, TransferTargets, TrashPage, TrashSummary, ViewerAnchor,
        ViewerPage, WindowDelta,
    },
    session::SessionSnapshot,
};

// The cursor must refer to the last row actually delivered, including when
// the byte budget cuts a page short. Never skip an oversized single record.
macro_rules! encode_window {
    ($window:expr) => {{
        let mut page = $window;
        loop {
            match $crate::query::encode(&page) {
                Err(suwop_core::query::StoreError::Invalid) if page.rows.len() > 1 => {
                    page.rows.truncate(page.rows.len() / 2);
                    page.next = page.rows.last().map(|row| row.ordinal);
                }
                result => break result,
            }
        }
    }};
}

#[derive(Default)]
struct Published {
    seq: u64,
    grants: Arc<SessionSnapshot>,
}

#[derive(Clone)]
pub struct Reader {
    pub catalog: Arc<Catalog>,
    pub(super) publication: Arc<RwLock<()>>,
    session: Arc<RwLock<Published>>,
}
impl Reader {
    pub fn new(model: &suwop_core::app::Model) -> Self {
        Self::with_session(model.catalog.clone(), SessionSnapshot::from_model(model))
    }
    fn with_session(catalog: Arc<Catalog>, session: SessionSnapshot) -> Self {
        Self {
            publication: Arc::default(),
            session: Arc::new(RwLock::new(Published {
                seq: catalog.seq().0,
                grants: Arc::new(session),
            })),
            catalog,
        }
    }
    pub fn publish(&self, model: &suwop_core::app::Model) {
        if let Ok(mut snapshot) = self.session.write() {
            snapshot.grants = Arc::new(SessionSnapshot::from_model(model));
            snapshot.seq = self.catalog.seq().0;
        }
    }
    pub(crate) fn read(&self, kind: u32, input: &[u8]) -> Result<Vec<u8>, StoreError> {
        // A long scan batch can be preparing writes while WAL still exposes
        // the last published gallery. Only use that exact immutable pair. If
        // a commit arrived first, release the reader lease before waiting.
        if matches!(kind, 1..=3 | 29) && !self.publication.is_poisoned() {
            let result = self.catalog.snapshot(|tx, seq| {
                let published = self.session.read().map_err(|_| StoreError::Storage)?;
                if published.seq != seq.0 {
                    return Ok(None);
                }
                let session = published.grants.clone();
                drop(published);
                Self::gallery(kind, input, tx, &session, seq.0).map(Some)
            })?;
            if let Some(bytes) = result {
                return Ok(bytes);
            }
        }
        // Pin SQLite and the published grants together. Otherwise a reader
        // can tag a pre-grant count of zero with the post-grant sequence.
        let publication = self.publication.read().map_err(|_| StoreError::Storage)?;
        let session = self
            .session
            .read()
            .map_err(|_| StoreError::Storage)?
            .grants
            .clone();
        if kind == 6 {
            let delta =
                serde_json::from_slice::<WindowDelta>(input)?.read(&self.catalog, &session)?;
            return encode_delta(&delta);
        }
        self.catalog.snapshot(|tx, seq| {
            // WAL permits long queries to overlap subsequent updates.
            drop(publication);
            macro_rules! read {
                ($t:ty) => {
                    encode(&serde_json::from_slice::<$t>(input)?.read(tx, &session, seq.0)?)
                };
            }

            match kind {
                1..=3 | 29 => Self::gallery(kind, input, tx, &session, seq.0),
                4 => read!(PhotoTiles),
                5 => read!(PositionOf),
                7 => read!(PhotoDetail),
                8 => read!(ViewerPage),
                9 => read!(Albums),
                10 => read!(SemanticHits),
                11 => read!(SelectionSummary),
                12 => read!(TransferTargets),
                13 => read!(Receipts),
                14 => read!(ReceiptDetail),
                15 => encode_window!(
                    serde_json::from_slice::<JournalPage>(input)?.window(tx, &session, seq.0)?
                ),
                16 => read!(TrashSummary),
                17 => encode_window!(
                    serde_json::from_slice::<TrashPage>(input)?.window(tx, &session, seq.0)?
                ),
                18 => read!(OrganizationPlaces),
                19 => read!(OrganizationDuplicates),
                20 => read!(OrganizationRecollections),
                21 => read!(OrganizationRecords),
                22 => read!(LibrarySummary),
                32 => read!(SearchOutline),
                31 => read!(suwop_core::query::shared_index::IndexExport),
                30 => read!(suwop_core::query::RawGapSearch),
                33 => read!(suwop_core::query::SuggestionSearch),
                34 => read!(suwop_core::query::MediaKindTally),
                35 => read!(suwop_core::query::CollectionLookup),
                50 => read!(suwop_core::query::BurstLookup),
                23 => read!(AssetRecord),
                24 => read!(CollectionPage),
                25 => read!(AlbumMembers),
                26 => read!(ViewerAnchor),
                27 => read!(ImportReadback),
                40 => read!(suwop_core::query::PhotoMap),
                41 => read!(suwop_core::query::RecentDays),
                42 => read!(suwop_core::query::Trips),
                43 => read!(suwop_core::query::AssetTiles),
                44 => read!(suwop_core::query::People),
                45 => read!(suwop_core::query::PinnedAlbums),
                28 => encode(
                    &serde_json::from_slice::<suwop_core::query::PositionOf>(input)?
                        .section(tx, &session, seq.0)?,
                ),
                _ => Err(StoreError::Invalid),
            }
        })
    }
    fn gallery(
        kind: u32,
        input: &[u8],
        tx: &suwop_core::query::ReadTx<'_>,
        session: &SessionSnapshot,
        seq: u64,
    ) -> Result<Vec<u8>, StoreError> {
        match kind {
            1 => encode(&serde_json::from_slice::<GalleryLayout>(input)?.read(tx, session, seq)?),
            2 => encode(&serde_json::from_slice::<DateSections>(input)?.read(tx, session, seq)?),
            3 => encode(&serde_json::from_slice::<GalleryPage>(input)?.read(tx, session, seq)?),
            29 => {
                encode(&serde_json::from_slice::<DateSections>(input)?.opening(tx, session, seq)?)
            }
            _ => Err(StoreError::Invalid),
        }
    }
}
// Two resident pages may have 512 selected rows. If they no longer fit
// one response, invalidate the layout instead of returning a partial patch
// or leaving stale badges on screen.
fn encode_delta(delta: &suwop_core::query::WindowDeltaReply) -> Result<Vec<u8>, StoreError> {
    use suwop_core::query::WindowDeltaReply::{Layout, Rows};
    match (encode(delta), delta) {
        (Err(StoreError::Invalid), Rows { seq, .. }) => encode(&Layout { seq: *seq }),
        (result, _) => result,
    }
}
fn encode(value: &impl serde::Serialize) -> Result<Vec<u8>, StoreError> {
    let bytes = value_envelope(&serde_json::to_vec(value)?);
    if bytes.len() > input_limits::QUERY_RESPONSE {
        return Err(StoreError::Invalid);
    }
    Ok(bytes)
}
static READERS: LazyLock<Mutex<BTreeMap<u64, Reader>>> = LazyLock::new(Mutex::default);
pub fn register(id: u64, reader: Reader) -> Result<(), String> {
    READERS
        .lock()
        .map_err(|_| "Gallery unavailable")?
        .insert(id, reader);
    Ok(())
}
pub fn remove(id: u64) {
    if let Ok(mut readers) = READERS.lock() {
        readers.remove(&id);
    }
}
pub fn lookup(id: u64) -> Option<Reader> {
    READERS.lock().ok()?.get(&id).cloned()
}

/// # Safety
/// The root is a live NUL-terminated UTF-8 directory path for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn suwop_open(root: *const c_char) -> u64 {
    if root.is_null() {
        return 0;
    }
    catch_unwind(|| {
        // SAFETY: The caller supplies the documented C string.
        let path = unsafe { CStr::from_ptr(root) }.to_str().ok()?;
        let catalog = Catalog::open(Path::new(path)).ok()?;
        let model = suwop_core::app::Model::with_catalog(catalog);
        let reader = Reader::new(&model);
        crate::register(model, Some(reader)).ok()
    })
    .ok()
    .flatten()
    .unwrap_or(0)
}

fn valid_size(kind: u32, len: usize) -> bool {
    (1..=input_limits::query_bytes(kind)).contains(&len)
}

/// # Safety
/// Input spans len readable bytes. `out_len` points to a writable `size_t`.
/// Release a non-null result once with `suwop_query_free` and its returned length.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn suwop_query(
    handle: u64,
    kind: u32,
    input: *const u8,
    len: usize,
    out_len: *mut usize,
) -> *mut u8 {
    if out_len.is_null() {
        return std::ptr::null_mut();
    }
    let result = catch_unwind(|| {
        if input.is_null() || !valid_size(kind, len) {
            return None;
        }
        let reader = lookup(handle)?;
        // SAFETY: Input is valid for len bytes by the ABI contract.
        reader
            .read(kind, unsafe { std::slice::from_raw_parts(input, len) })
            .ok()
    });
    let bytes = result
        .ok()
        .flatten()
        .unwrap_or_else(|| br#"{"error":"Gallery query failed"}"#.to_vec())
        .into_boxed_slice();
    #[cfg(feature = "perf")]
    if let Ok(mut calls) = crate::CALL_BYTES.lock() {
        calls
            .entry(1000 + kind.min(63))
            .or_default()
            .push([len, bytes.len()]);
    }
    // SAFETY: The caller owns the output length slot.
    unsafe {
        out_len.write(bytes.len());
    }
    Box::into_raw(bytes).cast()
}

/// # Safety
/// ptr and len are the unfreed allocation and exact length from `suwop_query`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn suwop_query_free(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        // SAFETY: Restores the boxed slice returned by suwop_query.
        unsafe {
            drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)));
        }
    }
}

#[cfg(feature = "perf")]
fn toggle_favorite(reader: &Reader, photo: i64) -> Result<(), suwop_repository::CommitError> {
    let c = &reader.catalog;
    let mut asset = c.snapshot(|tx, seq| {
        let session = reader.session.read().map_err(|_| StoreError::Storage)?;
        let tile = PhotoTiles {
            ids: vec![photo],
            spec: None,
        }
        .read(tx, &session.grants, seq.0)?
        .tiles
        .pop()
        .ok_or(StoreError::Invalid)?;
        tx.asset(&tile.preview.key)?.ok_or(StoreError::Invalid)
    })?;
    asset.is_favorite = !asset.is_favorite;
    c.write(|tx| {
        let scope = tx.scope(asset.key.provider, &asset.key.scope)?;
        tx.upsert_assets(scope, &[asset], suwop_repository::Upsert::Verified)
    })?;
    Ok(())
}

#[cfg(feature = "perf")]
pub fn performance(
    handle: u64,
    action: u32,
    input: &str,
) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    use suwop_repository::{
        ScanEnd,
        model::{Provider, ScanAccess},
    };
    let reader = lookup(handle).ok_or(StoreError::Invalid)?;
    let c = &reader.catalog;
    if action == 247 {
        #[derive(serde::Deserialize)]
        struct Seed {
            count: usize,
            zone: String,
            #[serde(default)]
            queries: bool,
        }
        let Seed {
            count,
            zone,
            queries,
        } = serde_json::from_str(input)?;
        if !matches!(count, 10_000 | 100_000) {
            return Err(StoreError::Invalid.into());
        }
        c.set_timeline_zone(&zone)?;
        let scan = c
            .write(|tx| {
                tx.set_apple_gate(true)?;
                let scope = tx.scope(Provider::Apple, "apple")?;
                tx.begin_scan(scope)
            })?
            .value;
        for first in (0..count).step_by(256) {
            let mut batch = suwop_core::synthetic::gallery_batch(first, 256.min(count - first));
            if queries {
                for a in &mut batch {
                    a.latitude = Some(35.);
                    a.longitude = Some(139.);
                }
            }
            c.write(|tx| tx.scan_batch(scan, &batch, &[]))?;
        }
        let end = ScanEnd::Full {
            access: ScanAccess::Full,
            scanned_at: 1_780_000_000.,
            token: None,
        };
        while !c.write(|tx| tx.finish_scan(scan, &end))?.value.finished {}
        if queries {
            let data = suwop_core::synthetic::generate(246, 200);
            seed_queries(c, &data.snapshots[0].assets)?;
            c.write(|tx| {
                for r in &data.receipts {
                    tx.fixture_receipt(r)?;
                }
                let scope = tx.scope(Provider::Immich, "immich")?;
                let item = suwop_core::trash::TrashItem {
                    asset: data.snapshots[1].assets[2].clone(),
                    identity: data.pending_trash[0].assets[0].clone(),
                };
                tx.put_trash(scope, &item.asset.key.asset_id, 0, &item)
            })?;
            c.persist_stage(&data.metadata_operations[0], None)?
                .authorize(&data.metadata_operations[0])?;
            c.write(|tx| {
                tx.grant_presentation(
                    tx.read().asset_pk(&data.metadata_operations[0].keys[0])?,
                    true,
                )
            })?;
        }
        reader
            .session
            .write()
            .map_err(|_| StoreError::Storage)?
            .grants = Arc::new(SessionSnapshot {
            albums: vec![(Provider::Apple, "apple".into(), ScanAccess::Full)].into(),
            apple_ok: true,
            current: 1,
            full: 1,
            ready: true,
            ..Default::default()
        });
    } else {
        toggle_favorite(&reader, serde_json::from_str(input)?)?;
    }
    Ok(serde_json::json!(true))
}

#[cfg(test)]
mod tests {
    #[test]
    fn oversized_delta_invalidates_without_truncating_badges()
    -> Result<(), Box<dyn std::error::Error>> {
        use suwop_core::query::WindowDeltaReply::{Layout, Rows};
        let delta = Rows {
            seq: 42,
            tiles: vec![],
            counts: None,
            removed: vec![i64::MAX; crate::input_limits::QUERY_RESPONSE / 16],
        };
        assert_eq!(
            super::encode_delta(&delta)?,
            super::encode(&Layout { seq: 42 })?
        );
        Ok(())
    }

    #[test]
    fn response_budget_preserves_the_last_delivered_cursor()
    -> Result<(), Box<dyn std::error::Error>> {
        use suwop_core::{
            query::{AppleTrashSummary, HistoryRecord, JournalEntry, JournalWindow},
            trash::AppleTrashOutcome,
        };
        let page = |count: i64, size| JournalWindow {
            rows: (1..=count)
                .rev()
                .map(|ordinal| JournalEntry {
                    ordinal,
                    record: HistoryRecord::AppleTrash(Box::new(AppleTrashSummary {
                        id: ordinal.to_string(),
                        count: 1,
                        names: vec!["x".repeat(size)],
                        outcome: AppleTrashOutcome::Unknown,
                        visibility: None,
                    })),
                    restore: None,
                    photos_handoff: None,
                    visibility: None,
                })
                .collect(),
            next: None,
        };
        let cap = crate::input_limits::QUERY_RESPONSE;
        let bytes = encode_window!(page(4_i64, cap / 3))?;
        assert!(bytes.len() <= cap);
        let data: serde_json::Value = serde_json::from_slice(&bytes)?;
        let result: JournalWindow = serde_json::from_value(data["value"].clone())?;
        assert_eq!(result.rows.len(), 2);
        assert_eq!(result.next, Some(3));
        assert!(encode_window!(page(1, cap)).is_err());
        Ok(())
    }

    #[test]
    fn catalog_refresh_publishes_access_on_resolve_and_revokes_on_update()
    -> Result<(), Box<dyn std::error::Error>> {
        use serde_json::{Value, json};
        use suwop_core::{
            app::Model,
            domain::{LibrarySnapshot, Provider, ScanAccess},
        };
        let model = Model {
            ready: true,
            ..Model::default()
        };
        let catalog = model.catalog.clone();
        catalog.write(|tx| tx.put_kv("apple.scope", &"apple", None))?;
        let reader = super::Reader::new(&model);
        let handle = crate::register(model, Some(reader))?;
        let reader = super::lookup(handle).ok_or("missing reader")?;
        assert!(std::sync::Arc::ptr_eq(&catalog, &reader.catalog));
        let call = |action, input: Value| -> Result<Vec<Value>, Box<dyn std::error::Error>> {
            let bytes = crate::execute_core(handle, action, &input.to_string())
                .map_err(crate::CallFailure::into_message)?;
            Ok(serde_json::from_slice(&bytes)?)
        };
        let mut effects = call(0, json!({"type":"refresh","permission":false,"now":10}))?;
        assert!(reader.session.read().map_err(|_| "session")?.grants.busy);
        let snapshot = LibrarySnapshot {
            provider: Provider::Apple,
            scope: "apple".into(),
            access: ScanAccess::Full,
            assets: vec![],
            scanned_at: Some(10.),
        };
        while let Some(effect) = effects.pop() {
            let op = &effect["effect"]["Io"];
            let reply = match op["type"].as_str() {
                Some("appleScanOpen") => json!(snapshot),
                Some("persist") => Value::Null,
                _ => return Err("unexpected effect".into()),
            };
            effects.extend(call(
                1,
                json!({"id":effect["id"],"response":{"value":reply,"error":null}}),
            )?);
        }
        let session = reader.session.read().map_err(|_| "session")?.grants.clone();
        assert!(session.apple_ok && !session.busy);
        assert_eq!(catalog.read(|tx| tx.access_masks(&session.roster))?, (1, 1));
        call(0, json!({"type":"appleChanged"}))?;
        assert!(
            !reader
                .session
                .read()
                .map_err(|_| "session")?
                .grants
                .apple_ok
        );
        crate::suwop_drop(handle);
        Ok(())
    }

    #[test]
    fn every_query_rejects_oversize_input_before_decoding() {
        for unknown in [0, 36, 39, 46, 49, 51] {
            assert_eq!(crate::input_limits::query_bytes(unknown), 0);
        }
        for kind in (1..=35).chain(40..=45).chain([50]) {
            let cap = crate::input_limits::query_bytes(kind);
            assert!(cap > 0 && cap <= 128 * 1024);
            assert!(super::valid_size(kind, cap));
            assert!(!super::valid_size(kind, cap + 1));
            assert!(!super::valid_size(kind, 0));
        }
    }

    #[test]
    fn envelope_included_in_response_limit() {
        let cap = crate::input_limits::QUERY_RESPONSE;
        assert_eq!(
            super::encode(&"x".repeat(cap - 12)).ok().map(|v| v.len()),
            Some(cap)
        );
        assert!(super::encode(&"x".repeat(cap - 11)).is_err());
    }
}

#[cfg(all(test, feature = "perf"))]
mod gallery_tests {
    use super::{Reader, performance};
    use std::sync::Arc;
    use suwop_core::{
        browser::{BrowserOptions, PhotoFilter, PhotoSort},
        query::{
            DateSections, GalleryLayout, GalleryPage, Grouping, PhotoTiles, PositionOf,
            WindowDelta, WindowDeltaReply,
        },
        session::SessionSnapshot,
        synthetic,
    };
    use suwop_repository::{
        Catalog, Upsert,
        fixture::CatalogFixture,
        model::{LibrarySnapshot, Provider, ResourceRole, ScanAccess},
        unify,
    };
    type Test = Result<(), Box<dyn std::error::Error>>;
    fn session() -> SessionSnapshot {
        SessionSnapshot {
            current: 1,
            full: 1,
            apple_ok: true,
            ready: true,
            ..Default::default()
        }
    }

    #[test]
    fn layout_waits_for_grant_publication_after_commit() -> Test {
        let catalog = CatalogFixture::new()
            .snapshot(LibrarySnapshot {
                provider: Provider::Apple,
                scope: "apple".into(),
                assets: synthetic::gallery_batch(0, 1),
                access: ScanAccess::Full,
                scanned_at: Some(10.),
            })
            .build()?;
        let reader = Reader::with_session(catalog, SessionSnapshot::default());
        let input = serde_json::to_vec(&GalleryLayout {
            spec: BrowserOptions::default(),
            grouping: Grouping::All,
        })?;
        let publishing = reader.publication.write().map_err(|_| "publication")?;
        // Pre-commit, this same writer must not block a pinned layout.
        let (probe, received) = std::sync::mpsc::channel();
        let concurrent = reader.clone();
        let old = input.clone();
        let before = std::thread::spawn(move || {
            let _ = probe.send(concurrent.read(1, &old));
        });
        let bytes = received.recv_timeout(std::time::Duration::from_secs(2))??;
        before.join().map_err(|_| "read panicked")?;
        let layout: serde_json::Value = serde_json::from_slice(&bytes)?;
        assert_eq!(layout["value"]["total"], 0);
        reader.catalog.write(|tx| tx.set_apple_gate(true))?;
        let (tx, rx) = std::sync::mpsc::channel();
        let concurrent = reader.clone();
        let query = std::thread::spawn(move || {
            let result = concurrent.read(1, &input);
            let _ = tx.send(());
            result
        });
        let early = rx
            .recv_timeout(std::time::Duration::from_millis(100))
            .is_ok();
        reader.session.write().map_err(|_| "session")?.grants = Arc::new(session());
        drop(publishing);
        let bytes = query.join().map_err(|_| "read panicked")??;
        let layout: serde_json::Value = serde_json::from_slice(&bytes)?;
        assert_eq!(layout["value"]["total"], 1, "{layout}");
        assert!(!early, "the grant must be published before reading");
        Ok(())
    }

    #[test]
    fn layout_stays_bounded_and_fixture_favorite_patches_one_row() -> Test {
        let mut sizes = vec![];
        for count in [10_000, 100_000] {
            let catalog = Catalog::open_temp()?;
            let reader = Reader {
                publication: Arc::default(),
                catalog: catalog.clone(),
                session: Arc::default(),
            };
            let id = crate::register(
                suwop_core::app::Model::with_catalog(reader.catalog.clone()),
                Some(reader.clone()),
            )?;
            performance(
                id,
                247,
                &format!(r#"{{"zone":"Asia/Tokyo","count":{count}}}"#),
            )?;
            let input = GalleryLayout {
                spec: BrowserOptions::default(),
                grouping: Grouping::Years,
            };
            let bytes = reader.read(1, &serde_json::to_vec(&input)?)?;
            let value: serde_json::Value = serde_json::from_slice(&bytes)?;
            assert_eq!(value["value"]["total"], count);
            sizes.push(bytes.len());
            let opening = serde_json::to_vec(&DateSections {
                spec: BrowserOptions::default(),
                grouping: Grouping::All,
                after: None,
                limit: 16,
            })?;
            let head: serde_json::Value = serde_json::from_slice(&reader.read(29, &opening)?)?;
            let full: serde_json::Value = serde_json::from_slice(&reader.read(2, &opening)?)?;
            let short = &head["value"]["sections"][0];
            let normal = &full["value"]["sections"][0];
            assert_eq!(short["count"], count);
            assert_eq!(short["start"], normal["start"]);
            assert!(short["anchors"].as_array().is_none_or(Vec::is_empty));
            assert!(normal["anchors"].as_array().is_some_and(|a| !a.is_empty()));
            let since = catalog.seq().0;
            performance(id, 248, "1")?;
            let delta = WindowDelta {
                spec: BrowserOptions::default(),
                grouping: Grouping::Years,
                since,
                visible: vec![1, 2],
            };
            assert!(
                matches!(delta.read(&catalog,&session())?,WindowDeltaReply::Rows{tiles,..} if tiles.len()==1 && tiles[0].id==1)
            );
            crate::suwop_drop(id);
        }
        assert!(sizes.iter().all(|&size| size <= 256), "{sizes:?}");
        Ok(())
    }

    #[test]
    fn oversized_tile_fails_at_the_abi_without_exposing_the_revision() -> Test {
        let mut assets = synthetic::gallery_batch(0, 1);
        assets[0].revision = "private".repeat(40_000);
        let catalog = CatalogFixture::new()
            .snapshot(LibrarySnapshot {
                provider: Provider::Apple,
                scope: "apple".into(),
                assets,
                access: ScanAccess::Full,
                scanned_at: Some(1_700_000_000.),
            })
            .build()?;
        let reader = Reader::with_session(catalog, session());
        let handle = crate::register(
            suwop_core::app::Model::with_catalog(reader.catalog.clone()),
            Some(reader),
        )?;
        let body = br#"{"ids":[1]}"#;
        let mut len = 0;
        // SAFETY: The input and length slot live until return. The response is released exactly once.
        let bytes = unsafe {
            let ptr = super::suwop_query(handle, 4, body.as_ptr(), body.len(), &raw mut len);
            assert!(!ptr.is_null());
            let bytes = std::slice::from_raw_parts(ptr, len).to_vec();
            super::suwop_query_free(ptr, len);
            bytes
        };
        crate::suwop_drop(handle);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&bytes)?,
            serde_json::json!({"error":"Gallery query failed"})
        );
        Ok(())
    }

    #[test]
    fn updates_invalidate_only_affected_windows() -> Test {
        let catalog = Catalog::open_temp()?;
        let mut batch = synthetic::gallery_batch(0, 2);
        let scope = catalog
            .write(|tx| {
                let scope = tx.scope(Provider::Apple, "apple")?;
                tx.upsert_assets(scope, &batch, Upsert::Verified)?;
                Ok(scope)
            })?
            .value;
        let mut request = WindowDelta {
            spec: BrowserOptions::default(),
            grouping: Grouping::All,
            since: catalog.seq().0,
            visible: vec![1, 2],
        };
        catalog.write(|_| Ok(()))?;
        assert!(matches!(
            request.read(&catalog, &session())?,
            WindowDeltaReply::Unchanged { .. }
        ));
        batch[0].is_favorite = !batch[0].is_favorite;
        catalog.write(|tx| tx.upsert_assets(scope, &batch[..1], Upsert::Verified))?;
        assert!(
            matches!(request.read(&catalog,&session())?,WindowDeltaReply::Rows{tiles,..} if tiles.len()==1 && (tiles[0].badges&1!=0)==batch[0].is_favorite)
        );
        let mut outside = request.clone();
        outside.visible.clear();
        let reply = outside.read(&catalog, &session())?;
        let expected = catalog.snapshot(|tx, seq| {
            GalleryLayout {
                spec: BrowserOptions::default(),
                grouping: Grouping::All,
            }
            .read(tx, &session(), seq.0)
        })?;
        assert!(matches!(
            reply,
            WindowDeltaReply::Rows { counts: Some(counts), tiles, .. }
            if tiles.is_empty() && counts.favorites == expected.counts.favorites
        ));
        request.spec.filter = PhotoFilter::Favorites;
        assert!(matches!(
            request.read(&catalog, &session())?,
            WindowDeltaReply::Layout { .. }
        ));
        request.spec.filter = PhotoFilter::All;
        request.since = catalog.seq().0;
        batch[0].captured_at = None;
        catalog.write(|tx| tx.upsert_assets(scope, &batch[..1], Upsert::Verified))?;
        assert!(matches!(
            request.read(&catalog, &session())?,
            WindowDeltaReply::Layout { .. }
        ));
        request.since = catalog.seq().0;
        for _ in 0..65 {
            catalog.write(|_| Ok(()))?;
        }
        assert!(matches!(
            request.read(&catalog, &session())?,
            WindowDeltaReply::Layout { .. }
        ));
        Ok(())
    }

    #[test]
    fn gregorian_boundaries_follow_reported_zone() -> Test {
        let mut batch = synthetic::gallery_batch(0, 2);
        batch[0].captured_at = Some(1_609_430_400.);
        batch[1].captured_at = None;
        for (zone, expected) in [
            ("Asia/Tokyo", 20_210_101),
            ("America/Los_Angeles", 20_201_231),
        ] {
            let c = Catalog::open_temp()?;
            c.set_timeline_zone(zone)?;
            c.write(|tx| {
                let scope = tx.scope(Provider::Apple, "apple")?;
                tx.upsert_assets(scope, &batch, Upsert::Verified)
            })?;
            for (grouping, divisor) in [
                (Grouping::Days, 1),
                (Grouping::Months, 100),
                (Grouping::Years, 10000),
            ] {
                let request = DateSections {
                    spec: BrowserOptions::default(),
                    grouping,
                    after: None,
                    limit: 2,
                };
                let reply = c.snapshot(|tx, s| request.read(tx, &session(), s.0))?;
                assert_eq!(reply.sections[0].key, Some(expected / divisor));
                assert_eq!(reply.sections[1].key, None);
            }
        }
        Ok(())
    }

    #[test]
    fn paged_queries_match_unified_photos() -> Test {
        use PhotoFilter::{All, Favorites, Live, Photos, Raw, Videos};
        use ResourceRole::{Image, LiveVideo, RawImage, Video};
        let mut assets = synthetic::gallery_batch(0, 10_000);
        for (i, a) in assets.iter_mut().enumerate() {
            a.captured_at = Some(
                [
                    1_609_459_200.,
                    1_609_545_600.,
                    1_612_137_600.,
                    1_640_995_200.,
                ][i % 4],
            );
            a.resources[0].role = [Image, Video, RawImage, LiveVideo][i / 4 % 4];
        }
        let snapshot = LibrarySnapshot {
            provider: Provider::Apple,
            scope: "apple".into(),
            assets,
            access: ScanAccess::Full,
            scanned_at: Some(1_700_000_000.),
        };
        let photos = unify::photos(std::slice::from_ref(&snapshot), &[]);
        let catalog = CatalogFixture::new().snapshot(snapshot).build()?;
        let mut reference = vec![];
        for p in &photos {
            let a = &p.assets[0];
            let id = i64::from_str_radix(&a.key.asset_id[24..], 16)? - 1000;
            let index = id / 20 * 10 + id % 20;
            let day = [20_210_101, 20_210_102, 20_210_201, 20_220_101][usize::try_from(index % 4)?];
            reference.push((index + 1, day, a));
        }
        for (filter, sort, grouping) in [
            (All, PhotoSort::Newest, Grouping::All),
            (All, PhotoSort::Oldest, Grouping::Days),
            (Favorites, PhotoSort::Newest, Grouping::Months),
            (Photos, PhotoSort::Name, Grouping::Years),
            (Videos, PhotoSort::Name, Grouping::All),
            (Raw, PhotoSort::Oldest, Grouping::Months),
            (Live, PhotoSort::Newest, Grouping::Years),
        ] {
            let spec = BrowserOptions {
                filter,
                sort,
                ..Default::default()
            };
            let mut expected: Vec<_> = reference
                .iter()
                .filter(|(_, _, a)| {
                    let role = a.resources[0].role;
                    match filter {
                        All => true,
                        Favorites => a.is_favorite,
                        Photos => role != Video,
                        Videos => role == Video,
                        Raw => role == RawImage,
                        Live => role == LiveVideo,
                    }
                })
                .collect();
            let key = |day: i32| match grouping {
                Grouping::All => None,
                Grouping::Days => Some(day),
                Grouping::Months => Some(day / 100),
                Grouping::Years => Some(day / 10000),
            };
            expected.sort_by(|(i, d, a), (j, e, b)| match sort {
                PhotoSort::Newest | PhotoSort::AddedNewest => (e, j).cmp(&(d, i)),
                PhotoSort::Oldest | PhotoSort::AddedOldest => (d, i).cmp(&(e, j)),
                PhotoSort::Name => key(*e)
                    .cmp(&key(*d))
                    .then_with(|| (&a.name, i).cmp(&(&b.name, j))),
            });
            assert_pages(&catalog, &spec, grouping, &expected, key)?;
        }
        Ok(())
    }

    fn assert_pages(
        catalog: &Catalog,
        spec: &BrowserOptions,
        grouping: Grouping,
        expected: &[&(i64, i32, &suwop_repository::model::StoredAsset)],
        key: impl Fn(i32) -> Option<i32>,
    ) -> Test {
        catalog.snapshot(|tx, s| {
            let seq = s.0;
            let layout = GalleryLayout {
                spec: spec.clone(),
                grouping,
            }
            .read(tx, &session(), seq)?;
            assert_eq!(layout.total as usize, expected.len());
            let mut sections = DateSections {
                spec: spec.clone(),
                grouping,
                limit: 1,
                after: None,
            };
            let mut n = 0;
            let mut groups = 0;
            loop {
                let page = sections.read(tx, &session(), seq)?;
                for section in page.sections {
                    groups += 1;
                    let mut anchors = vec![section.start];
                    anchors.extend(section.anchors);
                    for offset in (0..section.count).step_by(256) {
                        let request = GalleryPage {
                            spec: spec.clone(),
                            grouping,
                            section: section.key,
                            anchor: anchors[offset as usize / 4096].clone(),
                            skip: offset % 4096,
                            limit: 256,
                        };
                        let tiles = request.read(tx, &session(), seq)?;
                        assert_eq!(
                            tiles.tiles.len(),
                            (section.count - offset).min(256) as usize
                        );
                        if offset == 0 {
                            assert_eq!(
                                serde_json::to_vec(&tiles)?,
                                serde_json::to_vec(&request.read(tx, &session(), seq)?)?
                            );
                        }
                        for tile in &tiles.tiles {
                            let (id, day, a) = *expected[n];
                            assert_eq!(
                                (tile.id, section.key, &tile.preview.key),
                                (id, key(day), &a.key)
                            );
                            n += 1;
                        }
                        if offset + 256 >= section.count {
                            let tile = &tiles.tiles[0];
                            let lookup = PositionOf {
                                spec: spec.clone(),
                                grouping,
                                cursor: tile.cursor.clone(),
                                anchors: anchors.clone(),
                            };
                            let hint = lookup.section(tx, &session(), seq)?;
                            assert_eq!((hint.seq, hint.key), (seq, section.key));
                            let position = lookup.read(tx, &session(), seq)?;
                            assert_eq!((position.index, position.section), (offset, section.key));
                            let by_id = PhotoTiles {
                                ids: vec![tile.id],
                                spec: None,
                            }
                            .read(tx, &session(), seq)?;
                            assert_eq!(by_id.tiles[0].preview.key, tile.preview.key);
                        }
                    }
                }
                sections.after = page.next;
                if sections.after.is_none() {
                    break;
                }
            }
            assert_eq!((n, groups), (expected.len(), layout.sections));
            Ok(())
        })?;
        Ok(())
    }
}

#[cfg(feature = "perf")]
fn seed_queries(
    c: &Catalog,
    assets: &[suwop_repository::model::StoredAsset],
) -> Result<(), suwop_repository::CommitError> {
    use suwop_repository::model::{Provider, ScanAccess};
    c.write(|tx| {
        let scope = tx.scope(Provider::Apple, "apple")?;
        tx.put_album_scope(scope, ScanAccess::Full, &Vec::<String>::new())?;
        let permissions = suwop_core::albums::AlbumPermissions {
            add: true,
            ..Default::default()
        };
        for (i, batch) in assets.chunks(50).take(100).enumerate() {
            let id = tx.put_album(
                scope,
                &i.to_string(),
                i64::try_from(i).map_err(|_| StoreError::Invalid)?,
                "Fixture",
                &permissions,
            )?;
            tx.put_members(
                id,
                0,
                &batch
                    .iter()
                    .map(|a| a.key.asset_id.clone())
                    .collect::<Vec<_>>(),
            )?;
        }
        if let Some(asset) = assets.first() {
            tx.set_description(&asset.key, Some("さくら"))?;
        }
        tx.seed_hits(100_000)
    })?;
    Ok(())
}
#[cfg(feature = "perf")]
fn p95_ms(
    reader: &Reader,
    kind: u32,
    input: &serde_json::Value,
) -> Result<f64, Box<dyn std::error::Error>> {
    let input = serde_json::to_vec(input)?;
    let mut times = vec![];
    for _ in 0..20 {
        let start = std::time::Instant::now();
        let bytes = reader.read(kind, &input)?;
        times.push(start.elapsed().as_secs_f64() * 1000.);
        let reply: serde_json::Value = serde_json::from_slice(&bytes)?;
        let value = &reply["value"];
        let count = match kind {
            1 => value["total"].as_u64().unwrap_or_default(),
            7 => value["members"].as_array().map_or(0, Vec::len) as u64,
            26 => value["position"]["index"].as_u64().unwrap_or_default(),
            8 => value["items"].as_array().map_or(0, Vec::len) as u64,
            32 => value["periods"].as_array().map_or(0, Vec::len) as u64,
            _ => value.as_array().map_or(0, Vec::len) as u64,
        };
        if count == 0 || (kind == 10 && count != 20) {
            return Err("Invalid query fixture".into());
        }
    }
    times.sort_by(f64::total_cmp);
    Ok(times[18])
}
#[cfg(feature = "perf")]
pub(crate) fn metrics(
    c: &Arc<Catalog>,
    assets: &[suwop_repository::model::StoredAsset],
) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    use serde_json::json;
    use suwop_core::{browser::BrowserOptions, query::WindowSource};
    use suwop_repository::model::{Provider, ScanAccess};
    seed_queries(c, assets)?;
    let session = SessionSnapshot {
        current: 7,
        full: 7,
        albums: vec![(Provider::Apple, "apple".into(), ScanAccess::Full)].into(),
        apple_ok: true,
        ready: true,
        ..Default::default()
    };
    let cursor = c.snapshot(|tx, seq| {
        Ok(PhotoTiles {
            ids: vec![1],
            spec: None,
        }
        .read(tx, &session, seq.0)?
        .tiles
        .pop()
        .ok_or(StoreError::Invalid)?
        .cursor)
    })?;
    let reader = Reader::with_session(c.clone(), session);
    let picker = BrowserOptions {
        source: Some(WindowSource::AlbumCandidates(
            suwop_core::albums::AlbumKey {
                provider: Provider::Apple,
                scope: "apple".into(),
                album_id: "0".into(),
            },
        )),
        ..Default::default()
    };
    let search = |query: &str| BrowserOptions {
        query: query.into(),
        reference_day: Some(20_260_601),
        ..Default::default()
    };
    let mut result = json!({});
    for (metric, kind, input) in [
        ("photo_detail", 7, json!({"id":1})),
        (
            "viewer_page",
            8,
            json!({"spec":BrowserOptions::default(),"cursor":cursor,"before":8,"after":8}),
        ),
        (
            "viewer_place",
            26,
            json!({"key":assets[assets.len() / 2].key,"spec":BrowserOptions::default(),"grouping":"all"}),
        ),
        ("albums", 9, json!({"limit":100})),
        ("picker_layout", 1, json!({"spec":picker,"grouping":"all"})),
        (
            "text_layout",
            1,
            json!({"spec":search("IMG_00"),"grouping":"all"}),
        ),
        (
            "kana_layout",
            1,
            json!({"spec":search("サクラ"),"grouping":"all"}),
        ),
        (
            "phrase_layout",
            1,
            json!({"spec":search("去年の夏のIMG"),"grouping":"all"}),
        ),
        (
            "year_layout",
            1,
            json!({"spec":search("2025年"),"grouping":"all"}),
        ),
        ("library_outline", 32, json!({"spec":search("")})),
        ("search_outline", 32, json!({"spec":search("IMG_00")})),
        (
            "semantic_hits",
            10,
            json!({"modelKey":"fixture","vector":[1.,0.],"limit":20}),
        ),
        (
            "semantic_hits_in_year",
            10,
            json!({"modelKey":"fixture","vector":[1.,0.],"limit":20,"spec":search("去年")}),
        ),
        ("organization_places", 18, json!({"limit":100})),
        ("receipts", 13, json!({"limit":100})),
    ] {
        result[format!("{metric}_p95_ms")] = json!(p95_ms(&reader, kind, &input)?);
    }
    Ok(result)
}
