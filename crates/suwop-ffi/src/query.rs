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
        Catalog, DateSections, GalleryLayout, GalleryPage, PhotoTiles, PositionOf, StoreError,
        WindowDelta,
    },
    session::SessionSnapshot,
};

#[derive(Clone)]
pub struct Reader {
    pub catalog: Arc<Catalog>,
    session: Arc<RwLock<Arc<SessionSnapshot>>>,
}
impl Reader {
    pub fn publish(&self, model: &suwop_core::app::Model) {
        if let Ok(mut snapshot) = self.session.write() {
            *snapshot = Arc::new(SessionSnapshot::from_model(model));
        }
    }
    fn read(&self, kind: u32, input: &[u8]) -> Result<Vec<u8>, StoreError> {
        let session = self
            .session
            .read()
            .map_err(|_| StoreError::Storage)?
            .clone();
        if kind == 6 {
            return encode(
                &serde_json::from_slice::<WindowDelta>(input)?.read(&self.catalog, &session)?,
            );
        }
        self.catalog.snapshot(|tx, seq| {
            macro_rules! read {
                ($t:ty) => {
                    encode(&serde_json::from_slice::<$t>(input)?.read(tx, &session, seq.0)?)
                };
            }
            match kind {
                1 => read!(GalleryLayout),
                2 => read!(DateSections),
                3 => read!(GalleryPage),
                4 => read!(PhotoTiles),
                5 => read!(PositionOf),
                _ => Err(StoreError::Invalid),
            }
        })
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
        crate::register(
            suwop_core::app::Model::default(),
            Some(Reader {
                catalog,
                session: Arc::default(),
            }),
        )
        .ok()
    })
    .ok()
    .flatten()
    .unwrap_or(0)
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
        if input.is_null() || len == 0 || len > input_limits::query_bytes(kind) {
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
            .entry(1000 + kind.min(6))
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
pub fn performance(
    handle: u64,
    action: u32,
    input: &str,
) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    use suwop_catalog::{
        ScanEnd, Upsert,
        model::{Provider, ScanAccess},
    };
    let reader = lookup(handle).ok_or(StoreError::Invalid)?;
    let c = &reader.catalog;
    if action == 247 {
        #[derive(serde::Deserialize)]
        struct Seed {
            count: usize,
            zone: String,
        }
        let Seed { count, zone } = serde_json::from_str(input)?;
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
            let batch = suwop_core::synthetic::gallery_batch(first, 256.min(count - first));
            c.write(|tx| tx.scan_batch(scan, &batch, &[]))?;
        }
        let end = ScanEnd::Full {
            access: ScanAccess::Full,
            scanned_at: 1_780_000_000.,
            token: None,
        };
        while !c.write(|tx| tx.finish_scan(scan, &end))?.value.finished {}
        *reader.session.write().map_err(|_| StoreError::Storage)? = Arc::new(SessionSnapshot {
            apple_ok: true,
            current: 1,
            full: 1,
            ready: true,
            ..Default::default()
        });
    } else {
        let id = serde_json::from_str(input)?;
        let mut asset = c.snapshot(|tx, seq| {
            let session = reader.session.read().map_err(|_| StoreError::Storage)?;
            let tile = PhotoTiles { ids: vec![id] }
                .read(tx, &session, seq.0)?
                .tiles
                .pop()
                .ok_or(StoreError::Invalid)?;
            tx.asset(&tile.preview.key)?.ok_or(StoreError::Invalid)
        })?;
        asset.is_favorite = !asset.is_favorite;
        c.write(|tx| {
            let scope = tx.scope(asset.key.provider, &asset.key.scope)?;
            tx.upsert_assets(scope, &[asset], Upsert::Verified)
        })?;
    }
    Ok(serde_json::json!(true))
}

#[cfg(test)]
mod tests {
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
    use suwop_catalog::{
        Catalog, Upsert,
        fixture::CatalogFixture,
        model::{LibrarySnapshot, Provider, ResourceRole, ScanAccess},
        unify,
    };
    use suwop_core::{
        browser::{BrowserOptions, PhotoFilter, PhotoSort},
        query::{
            DateSections, GalleryLayout, GalleryPage, Grouping, PhotoTiles, PositionOf,
            WindowDelta, WindowDeltaReply,
        },
        session::SessionSnapshot,
        synthetic,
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
    fn layout_stays_bounded_and_fixture_favorite_patches_one_row() -> Test {
        let mut sizes = vec![];
        for count in [10_000, 100_000] {
            let catalog = Catalog::open_temp()?;
            let reader = Reader {
                catalog: catalog.clone(),
                session: Arc::default(),
            };
            let id = crate::register(suwop_core::app::Model::default(), Some(reader.clone()))?;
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
        let reader = Reader {
            catalog,
            session: Arc::new(std::sync::RwLock::new(Arc::new(session()))),
        };
        let handle = crate::register(suwop_core::app::Model::default(), Some(reader))?;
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
                PhotoSort::Newest => (e, j).cmp(&(d, i)),
                PhotoSort::Oldest => (d, i).cmp(&(e, j)),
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
        expected: &[&(i64, i32, &suwop_catalog::model::StoredAsset)],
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
                            let position = PositionOf {
                                spec: spec.clone(),
                                grouping,
                                cursor: tile.cursor.clone(),
                                anchors: anchors.clone(),
                            }
                            .read(tx, &session(), seq)?;
                            assert_eq!((position.index, position.section), (offset, section.key));
                            let by_id =
                                PhotoTiles { ids: vec![tile.id] }.read(tx, &session(), seq)?;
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
