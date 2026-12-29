use super::queries::page;
use std::sync::Arc;
use suwop_catalog::{Upsert, fixture::CatalogFixture};
use suwop_core::{
    albums::AlbumPermissions,
    browser::{BrowserOptions, PhotoFilter},
    domain::{LibrarySnapshot, Provider, ResourceRole, ScanAccess, StoredAsset},
    query::*,
    session::SessionSnapshot,
    synthetic,
};

type Test = Result<(), Box<dyn std::error::Error>>;
type Day = (i32, u32, u32);

const SUNDAY: i32 = 20_261_227;

fn noon((year, month, day): Day) -> Option<f64> {
    let noon = chrono::NaiveDate::from_ymd_opt(year, month, day)?.and_hms_opt(12, 0, 0)?;
    Some(f64::from(u32::try_from(noon.and_utc().timestamp()).ok()?))
}

fn assets(photos: &[(&str, Day)]) -> Vec<StoredAsset> {
    let mut assets = synthetic::gallery_batch(0, photos.len());
    for (asset, (name, day)) in assets.iter_mut().zip(photos) {
        (*name).clone_into(&mut asset.name);
        (*name).clone_into(&mut asset.resources[0].name);
        asset.is_favorite = false;
        asset.captured_at = noon(*day);
    }
    assets
}

struct Library {
    catalog: Arc<Catalog>,
    assets: Vec<StoredAsset>,
    session: SessionSnapshot,
}

impl Library {
    fn new(assets: Vec<StoredAsset>) -> Result<Self, Box<dyn std::error::Error>> {
        let catalog = CatalogFixture::new()
            .snapshot(LibrarySnapshot {
                provider: Provider::Apple,
                scope: "apple".into(),
                assets: assets.clone(),
                access: ScanAccess::Full,
                scanned_at: Some(1_700_000_000.),
            })
            .build()?;
        catalog.write(|tx| {
            let scope = tx.scope(Provider::Apple, "apple")?;
            tx.put_album_scope(scope, ScanAccess::Full, &Vec::<String>::new())
        })?;
        Ok(Self {
            catalog,
            assets,
            session: SessionSnapshot {
                albums: vec![(Provider::Apple, "apple".into(), ScanAccess::Full)].into(),
                current: 7,
                full: 7,
                ready: true,
                apple_ok: true,
                ..Default::default()
            },
        })
    }

    fn album(&self, id: &str, title: &str, members: &[usize]) -> Test {
        let members: Vec<_> = members
            .iter()
            .map(|index| self.assets[*index].key.asset_id.clone())
            .collect();
        self.catalog.write(|tx| {
            let scope = tx.scope(Provider::Apple, "apple")?;
            let album = tx.put_album(scope, id, 0, title, &AlbumPermissions::default())?;
            tx.put_members(album, 0, &members)
        })?;
        Ok(())
    }

    fn indexes(&self, tiles: &[PhotoTile]) -> Vec<usize> {
        let mut found: Vec<_> = tiles
            .iter()
            .filter_map(|tile| {
                self.assets
                    .iter()
                    .position(|asset| asset.key == tile.preview.key)
            })
            .collect();
        found.sort_unstable();
        found
    }

    fn find(&self, query: &str) -> Result<Vec<usize>, StoreError> {
        Ok(self.indexes(&page(&self.catalog, &self.session, search(query))?.tiles))
    }
}

fn search(query: &str) -> BrowserOptions {
    BrowserOptions {
        query: query.into(),
        reference_day: Some(SUNDAY),
        ..Default::default()
    }
}

fn seaside() -> Vec<StoredAsset> {
    let mut assets = assets(&[
        ("海.jpg", (2025, 7, 10)),
        ("海.mov", (2025, 7, 20)),
        ("海.heic", (2024, 7, 10)),
        ("山.jpg", (2025, 7, 10)),
        ("初雪.jpg", (2026, 12, 26)),
    ]);
    assets[1].resources[0].role = ResourceRole::Video;
    assets[3].is_favorite = true;
    assets
}

#[test]
fn a_word_finds_names_in_either_kana_and_any_width() -> Test {
    let library = Library::new(assets(&[
        ("さくら.jpg", (2025, 4, 1)),
        ("サクラ.jpg", (2025, 4, 1)),
        ("ｻｸﾗ.jpg", (2025, 4, 1)),
        ("がっき.jpg", (2025, 4, 1)),
        ("か\u{3099}っき.jpg", (2025, 4, 1)),
        ("Sakura.JPG", (2025, 4, 1)),
        ("ＵＳＪ.jpg", (2025, 7, 1)),
        ("ソースかつ丼.jpg", (2025, 4, 1)),
    ]))?;
    for (query, expected) in [
        ("さくら", vec![0, 1, 2]),
        ("サクラ", vec![0, 1, 2]),
        ("ｻｸﾗ", vec![0, 1, 2]),
        ("usj", vec![6]),
        ("ＵＳＪ", vec![6]),
        ("2025年夏のＵＳＪ", vec![6]),
        ("そーすカツ", vec![7]),
        ("がっき", vec![3, 4]),
        ("カ\u{3099}ッキ", vec![3, 4]),
        ("ＳＡＫＵＲＡ", vec![5]),
        ("さくら ガッキ", vec![]),
    ] {
        assert_eq!(library.find(query)?, expected, "{query}");
    }
    Ok(())
}

#[test]
fn dates_media_types_and_words_narrow_one_search() -> Test {
    let library = Library::new(seaside())?;
    for (query, expected) in [
        ("", vec![0, 1, 2, 3, 4]),
        ("2025年", vec![0, 1, 3]),
        ("2025年7月", vec![0, 1, 3]),
        ("7/10", vec![0, 2, 3]),
        ("7月", vec![0, 1, 2, 3]),
        ("昨日", vec![4]),
        ("今週", vec![4]),
        ("去年の夏の海", vec![0, 1]),
        ("去年の海の動画", vec![1]),
        ("海 2024", vec![2]),
        ("お気に入り", vec![3]),
        ("icloud", vec![0, 1, 2, 3, 4]),
        ("immich", vec![]),
        ("海の写真", vec![0, 1, 2]),
        ("冬", vec![4]),
        ("雪", vec![4]),
    ] {
        assert_eq!(library.find(query)?, expected, "{query}");
    }
    let videos = BrowserOptions {
        filter: PhotoFilter::Videos,
        ..search("海")
    };
    let tiles = page(&library.catalog, &library.session, videos)?.tiles;
    assert_eq!(library.indexes(&tiles), [1]);
    Ok(())
}

#[test]
fn a_date_is_not_found_inside_a_longer_number() -> Test {
    let library = Library::new(assets(&[
        ("a.jpg", (2025, 1, 5)),
        ("b.jpg", (2025, 10, 5)),
        ("c.jpg", (2025, 7, 1)),
        ("d.jpg", (2025, 7, 10)),
        ("scan 2025-1.jpg", (2026, 8, 1)),
        ("11月の紅葉.jpg", (2026, 8, 1)),
        ("アルバム1月.jpg", (2026, 8, 1)),
        ("昭和60年 家族.jpg", (2026, 8, 1)),
    ]))?;
    for (query, expected) in [
        ("2025-1", vec![0, 4]),
        ("2025-07-1", vec![2]),
        ("2025年1月", vec![0]),
        ("1月", vec![0, 6]),
        ("11月", vec![5]),
        ("昭和60年", vec![7]),
        ("20250710", vec![3]),
        ("2025", vec![0, 1, 2, 3, 4]),
    ] {
        assert_eq!(library.find(query)?, expected, "{query}");
    }
    Ok(())
}

#[test]
fn an_album_name_finds_its_photos_while_the_album_is_readable() -> Test {
    let mut library = Library::new(seaside())?;
    library.album("trip", "キョウト旅行", &[2, 3])?;
    assert_eq!(library.find("きょうと")?, [2, 3]);
    assert_eq!(library.find("2025年 キョウト")?, [3]);
    assert_eq!(library.find("京都")?, [] as [usize; 0]);

    let readable = library.session.albums.clone();
    library.session.albums = Arc::default();
    assert_eq!(library.find("きょうと")?, [] as [usize; 0]);
    library.session.albums = readable;
    library.session.apple_ok = false;
    assert_eq!(library.find("きょうと")?, [] as [usize; 0]);
    Ok(())
}

#[test]
fn an_album_change_reloads_only_windows_that_search() -> Test {
    let library = Library::new(seaside())?;
    let delta = |query: &str, since| {
        WindowDelta {
            spec: search(query),
            grouping: Grouping::All,
            since,
            visible: vec![1],
        }
        .read(&library.catalog, &library.session)
    };
    let since = library.catalog.seq().0;
    library.album("trip", "京都", &[0])?;
    assert!(matches!(
        delta("京都", since)?,
        WindowDeltaReply::Layout { .. }
    ));
    assert!(matches!(
        delta("", since)?,
        WindowDeltaReply::Unchanged { .. }
    ));
    Ok(())
}

#[test]
fn a_search_during_the_first_scan_uses_only_seen_photos() -> Test {
    let mut assets = assets(&[("first.jpg", (2025, 7, 10)), ("second.jpg", (2025, 7, 10))]);
    for asset in &mut assets {
        asset.is_favorite = true;
    }
    let catalog = Catalog::open_temp()?;
    catalog.write(|tx| {
        let scope = tx.scope(Provider::Apple, "apple")?;
        tx.upsert_assets(scope, &assets, Upsert::Verified)?;
        let scan = tx.begin_scan(scope)?;
        tx.scan_batch(scan, &assets[..1], &[])?;
        Ok(())
    })?;
    let library = Library {
        catalog,
        assets,
        session: SessionSnapshot::default(),
    };
    for (query, expected) in [
        ("2025年", vec![0]),
        ("2025-7", vec![0]),
        ("2025-1", vec![]),
        ("7月", vec![0]),
        ("お気に入り", vec![0]),
        ("icloud", vec![0]),
        ("jpg", vec![0]),
        ("second", vec![]),
        ("2024年", vec![]),
        ("動画", vec![]),
        ("immich", vec![]),
    ] {
        assert_eq!(library.find(query)?, expected, "{query}");
    }
    Ok(())
}

#[test]
fn a_search_ignores_an_apple_copy_that_may_not_be_shown() -> Test {
    let mut data = synthetic::generate(246, 20);
    let mut apple = data.snapshots.remove(0);
    let mut remote = data.snapshots.remove(0);
    apple.assets.truncate(1);
    remote.assets.truncate(2);
    apple.assets[0].name = "private.jpg".into();
    apple.assets[0].is_favorite = true;
    remote.assets[0].name = "shared.jpg".into();
    for asset in &mut remote.assets {
        asset.is_favorite = false;
    }
    let catalog = CatalogFixture::new()
        .snapshot(apple)
        .snapshot(remote)
        .build()?;
    let session = |apple_ok| SessionSnapshot {
        current: if apple_ok { 3 } else { 2 },
        full: if apple_ok { 3 } else { 2 },
        ready: true,
        apple_ok,
        ..Default::default()
    };
    for (query, readable, unreadable) in [
        ("shared", 1, 1),
        ("immich", 2, 2),
        ("private", 1, 0),
        ("お気に入り", 1, 0),
        ("icloud", 1, 0),
    ] {
        for (apple_ok, expected) in [(true, readable), (false, unreadable)] {
            let tiles = page(&catalog, &session(apple_ok), search(query))?.tiles;
            assert_eq!(tiles.len(), expected, "{query} {apple_ok}");
        }
    }
    Ok(())
}

#[test]
fn a_remote_album_finds_a_copy_that_the_scan_has_not_reached() -> Test {
    let mut data = synthetic::generate(246, 20);
    let mut apple = data.snapshots.remove(0);
    let mut remote = data.snapshots.remove(0);
    apple.assets.truncate(1);
    remote.assets.truncate(1);
    let shown = remote.assets[0].key.clone();
    let catalog = CatalogFixture::new()
        .snapshot(apple)
        .snapshot(remote)
        .build()?;
    catalog.write(|tx| {
        let scope = tx.scope(Provider::Immich, "immich")?;
        tx.put_album_scope(scope, ScanAccess::Full, &Vec::<String>::new())?;
        let album = tx.put_album(scope, "trip", 0, "旅行", &AlbumPermissions::default())?;
        tx.put_members(album, 0, std::slice::from_ref(&shown.asset_id))?;
        let scope = tx.scope(Provider::Apple, "apple")?;
        tx.begin_scan(scope)
    })?;
    let session = SessionSnapshot {
        albums: vec![(Provider::Immich, "immich".into(), ScanAccess::Full)].into(),
        current: 2,
        full: 2,
        ready: true,
        ..Default::default()
    };
    let tiles = page(&catalog, &session, search("旅行"))?.tiles;
    assert_eq!(tiles.len(), 1);
    assert_eq!(tiles[0].preview.key, shown);
    Ok(())
}

#[test]
fn a_search_with_too_many_words_is_refused() -> Test {
    let library = Library::new(seaside())?;
    assert!(library.find(&"a ".repeat(64)).is_ok());
    assert!(matches!(
        library.find(&"a ".repeat(65)),
        Err(StoreError::Invalid)
    ));
    Ok(())
}

#[test]
fn a_kind_is_not_found_in_a_name() -> Test {
    let mut photos = assets(&[
        ("DSC00001.dng", (2025, 1, 1)),
        ("DRAWING.JPG", (2025, 2, 1)),
        ("動画の表紙.jpg", (2025, 3, 1)),
    ]);
    photos[0].resources[0].role = ResourceRole::RawImage;
    let library = Library::new(photos)?;
    assert_eq!(library.find("RAW")?, [0]);
    assert_eq!(library.find("動画")?, [] as [usize; 0]);
    assert_eq!(library.find("表紙")?, [2]);
    Ok(())
}

#[test]
fn a_date_finds_a_photo_in_the_section_that_shows_it() -> Test {
    let mut data = synthetic::generate(246, 20);
    let mut apple = data.snapshots.remove(0);
    let mut remote = data.snapshots.remove(0);
    apple.assets.truncate(2);
    remote.assets.truncate(1);
    apple.assets[0].captured_at = noon((2024, 1, 1));
    apple.assets[1].captured_at = noon((2026, 1, 1));
    remote.assets[0].captured_at = noon((2025, 1, 1));
    let seen = apple.assets[1].clone();
    let shown = remote.assets[0].key.clone();
    let catalog = CatalogFixture::new()
        .snapshot(apple)
        .snapshot(remote)
        .build()?;
    let session = SessionSnapshot {
        current: 2,
        full: 2,
        ready: true,
        ..Default::default()
    };
    let finds = |query: &str| -> Result<bool, StoreError> {
        let tiles = page(&catalog, &session, search(query))?.tiles;
        Ok(tiles.iter().any(|tile| tile.preview.key == shown))
    };
    let years = || Ok::<_, StoreError>((finds("2024年")?, finds("2025年")?));
    assert_eq!(years()?, (true, false));
    catalog.write(|tx| {
        tx.set_apple_gate(false)?;
        let scope = tx.scope(Provider::Apple, "apple")?;
        let scan = tx.begin_apple_full_scan(scope)?;
        tx.scan_batch(scan, &[seen], &[])?;
        Ok(())
    })?;
    assert!(finds("immich")?);
    assert_eq!(years()?, (true, false));
    Ok(())
}
