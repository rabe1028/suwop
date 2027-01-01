use super::queries::page;
use suwop_core::{
    albums::{AlbumKey, AlbumPermissions},
    browser::BrowserOptions,
    domain::{AssetKey, LibrarySnapshot, Provider, ScanAccess, StoredAsset},
    immich_visibility::ImmichVisibility,
    organization::OrganizationDate,
    query::*,
    session::SessionSnapshot,
    synthetic,
};
use suwop_repository::{Upsert, fixture::CatalogFixture};

type Test = Result<(), Box<dyn std::error::Error>>;
type Place = (f64, f64);
const DAY: f64 = 86_400.;
/// Noon of 2025-01-01 in UTC, which is the zone of a new catalog.
const NEW_YEAR: f64 = 1_735_732_800.;
const TOKYO: Place = (35.681, 139.767);
const OSAKA: Place = (34.693, 135.502);
const IN_TOKYO: RecordGroup = RecordGroup::Place { cell: 356_813_977 };

fn session() -> SessionSnapshot {
    SessionSnapshot {
        albums: vec![(Provider::Apple, "apple".into(), ScanAccess::Full)].into(),
        current: 7,
        full: 7,
        ready: true,
        apple_ok: true,
        ..Default::default()
    }
}

fn closed() -> SessionSnapshot {
    SessionSnapshot {
        apple_ok: false,
        ..session()
    }
}

fn assets(photos: &[(Option<f64>, Option<Place>)]) -> Vec<StoredAsset> {
    synthetic::gallery_batch(0, photos.len())
        .into_iter()
        .zip(photos)
        .enumerate()
        .map(|(index, (mut asset, (day, place)))| {
            asset.captured_at = day.map(|day| NEW_YEAR + day * DAY);
            asset.latitude = place.map(|place| place.0);
            asset.longitude = place.map(|place| place.1);
            asset.resources[0].sha1 = Some(format!("{index:040x}"));
            asset
        })
        .collect()
}

fn library(assets: Vec<StoredAsset>) -> Result<std::sync::Arc<Catalog>, StoreError> {
    let provider = assets[0].key.provider;
    let scope = assets[0].key.scope.clone();
    CatalogFixture::new()
        .snapshot(LibrarySnapshot {
            provider,
            scope,
            assets,
            access: ScanAccess::Full,
            scanned_at: Some(NEW_YEAR),
        })
        .build()
        .map_err(|_| StoreError::Storage)
}

fn within(group: RecordGroup) -> BrowserOptions {
    BrowserOptions {
        source: Some(WindowSource::Records(group)),
        ..Default::default()
    }
}

fn places(catalog: &Catalog, s: &SessionSnapshot) -> Result<Vec<RecordGroupSummary>, StoreError> {
    let request = OrganizationPlaces {
        after: None,
        limit: 100,
    };
    catalog.read(|tx| request.read(tx, s, 0))
}

fn map(latitude: f64, longitude: f64, span: f64) -> PhotoMap {
    PhotoMap {
        latitude,
        longitude,
        latitude_span: span,
        longitude_span: span,
        across: 6,
    }
}

fn assert_grid_matches(
    catalog: &Catalog,
    session: &SessionSnapshot,
    groups: &[RecordGroupSummary],
) -> Test {
    for group in groups {
        let tiles = page(catalog, session, within(group.group.clone()))?.tiles;
        assert_eq!(
            u32::try_from(tiles.len()),
            Ok(group.count),
            "{:?}",
            group.group
        );
        assert_eq!(
            tiles.first().map(|tile| &tile.preview.key),
            group.cover.as_ref().map(|cover| &cover.key)
        );
    }
    Ok(())
}

#[test]
fn every_group_opens_as_exactly_the_photos_that_it_counts() -> Test {
    let catalog = library(assets(&[
        (Some(0.), Some(TOKYO)),
        (Some(0.1), Some(TOKYO)),
        (Some(1.), Some((35.689, 139.701))),
        (Some(2.), Some(OSAKA)),
        (Some(-366.), Some(OSAKA)),
        (Some(-365.9), None),
        (None, Some(OSAKA)),
        (None, None),
    ]))?;
    let session = session();
    let places = places(&catalog, &session)?;
    let dates = catalog.read(|tx| {
        OrganizationRecollections {
            reference: OrganizationDate {
                year: 2025,
                month: 1,
                day: 1,
                time_zone: "UTC".into(),
            },
        }
        .read(tx, &session, 0)
    })?;
    let (days, world, city) = catalog.read(|tx| {
        Ok((
            RecentDays { limit: 60 }.read(tx, &session, 0)?,
            map(0., 0., 360.).read(tx, &session, 0)?,
            map(TOKYO.0, TOKYO.1, 0.2).read(tx, &session, 0)?,
        ))
    })?;
    let counts = |groups: &[RecordGroupSummary]| -> Vec<u32> {
        groups.iter().map(|group| group.count).collect()
    };
    assert_eq!(counts(&places), [3, 2, 1]);
    assert_eq!(counts(&dates), [2]);
    assert_eq!(counts(&days), [1, 1, 2, 2]);
    assert_eq!(counts(&world), [6]);
    assert_eq!(counts(&city), [2, 1]);
    for groups in [places, dates, days, world, city] {
        assert_grid_matches(&catalog, &session, &groups)?;
    }
    Ok(())
}

#[test]
fn a_viewer_stays_inside_the_group() -> Test {
    let catalog = library(assets(&[
        (Some(0.), Some(TOKYO)),
        (Some(1.), Some(OSAKA)),
        (Some(2.), Some(TOKYO)),
        (Some(3.), Some(OSAKA)),
    ]))?;
    let spec = within(IN_TOKYO);
    let tiles = page(&catalog, &session(), spec.clone())?.tiles;
    assert_eq!(tiles.len(), 2);
    let shown = catalog.read(|tx| {
        ViewerPage {
            spec,
            cursor: tiles[0].cursor.clone(),
            before: 8,
            after: 8,
        }
        .read(tx, &session(), 0)
    })?;
    assert_eq!(
        shown.items.iter().map(|item| item.id).collect::<Vec<_>>(),
        tiles.iter().map(|tile| tile.id).collect::<Vec<_>>()
    );
    Ok(())
}

#[test]
fn any_changed_photo_reopens_a_group() -> Test {
    let mut photos = assets(&[(Some(0.), Some(TOKYO)), (Some(1.), Some(TOKYO))]);
    let catalog = library(photos.clone())?;
    let since = catalog.seq().0;
    photos[0].latitude = Some(OSAKA.0);
    catalog.write(|tx| {
        let scope = tx.scope(Provider::Apple, "apple")?;
        tx.upsert_assets(scope, &photos[..1], Upsert::Verified)
    })?;
    let delta = |spec| WindowDelta {
        spec,
        grouping: Grouping::All,
        since,
        visible: vec![1, 2],
    };
    assert!(matches!(
        delta(within(IN_TOKYO)).read(&catalog, &session())?,
        WindowDeltaReply::Layout { .. }
    ));
    assert!(matches!(
        delta(BrowserOptions::default()).read(&catalog, &session())?,
        WindowDeltaReply::Rows { .. }
    ));
    Ok(())
}

#[test]
fn archived_locked_and_closed_libraries_reach_no_group() -> Test {
    let mut remote = assets(&[(Some(0.), Some(TOKYO)); 3]);
    for asset in &mut remote {
        asset.key.provider = Provider::Immich;
        asset.key.scope = "immich".into();
    }
    remote[1].immich_visibility = Some(ImmichVisibility::Archive);
    remote[2].immich_visibility = Some(ImmichVisibility::Locked);
    let keys: Vec<_> = remote.iter().map(|asset| asset.key.clone()).collect();
    let catalog = library(remote)?;
    let disconnected = SessionSnapshot {
        current: 0,
        full: 0,
        ..session()
    };
    for (session, count) in [(session(), 1), (closed(), 1), (disconnected, 0)] {
        let tiles = catalog.read(|tx| AssetTiles { keys: keys.clone() }.read(tx, &session, 0))?;
        assert_eq!(
            tiles.iter().map(|tile| &tile.key).collect::<Vec<_>>(),
            keys.iter().take(count).collect::<Vec<_>>()
        );
        assert_eq!(places(&catalog, &session)?.len(), count);
        let clusters = catalog.read(|tx| map(0., 0., 360.).read(tx, &session, 0))?;
        assert_eq!(
            clusters.iter().map(|group| group.count).sum::<u32>(),
            u32::try_from(count)?
        );
        assert_grid_matches(&catalog, &session, &clusters)?;
        for group in [IN_TOKYO, RecordGroup::Assets { ids: vec![1, 2, 3] }] {
            assert_eq!(page(&catalog, &session, within(group))?.tiles.len(), count);
        }
    }
    let apple = library(assets(&[(Some(0.), Some(TOKYO))]))?;
    assert!(places(&apple, &closed())?.is_empty());
    assert!(
        apple
            .read(|tx| map(0., 0., 360.).read(tx, &closed(), 0))?
            .is_empty()
    );
    let new_year = RecordGroup::Days {
        first: 20_250_101,
        last: 20_250_101,
    };
    for group in [IN_TOKYO, new_year, RecordGroup::Assets { ids: vec![1] }] {
        let shown = |session| page(&apple, &session, within(group.clone()));
        assert!(shown(closed())?.tiles.is_empty());
        assert_eq!(shown(session())?.tiles.len(), 1);
    }
    Ok(())
}

#[test]
fn a_running_scan_shows_only_the_copies_that_it_has_seen() -> Test {
    let photos = assets(&[(Some(0.), Some(TOKYO)), (Some(1.), Some(TOKYO))]);
    let catalog = Catalog::open_temp()?;
    catalog.write(|tx| {
        let scope = tx.scope(Provider::Apple, "apple")?;
        tx.upsert_assets(scope, &photos, Upsert::Verified)?;
        let scan = tx.begin_scan(scope)?;
        tx.scan_batch(scan, &photos[..1], &[])?;
        Ok(())
    })?;
    let places = places(&catalog, &closed())?;
    assert_eq!(places.len(), 1);
    assert_eq!(places[0].count, 1);
    assert_grid_matches(&catalog, &closed(), &places)?;
    let clusters = catalog.read(|tx| map(0., 0., 360.).read(tx, &closed(), 0))?;
    assert_eq!(
        clusters.iter().map(|group| group.count).collect::<Vec<_>>(),
        [1]
    );
    assert_grid_matches(&catalog, &closed(), &clusters)?;
    let days = catalog.read(|tx| RecentDays { limit: 5 }.read(tx, &closed(), 0))?;
    assert_eq!(days.len(), 1);
    assert_grid_matches(&catalog, &closed(), &days)
}

#[test]
fn a_trip_shows_every_photo_of_its_days() -> Test {
    let mut photos: Vec<_> = (0..20)
        .map(|day| (Some(f64::from(day)), Some(TOKYO)))
        .collect();
    photos.extend([
        (Some(30.), Some(OSAKA)),
        (Some(31.), None),
        (Some(32.), Some(OSAKA)),
    ]);
    let catalog = library(assets(&photos))?;
    let trips = catalog.read(|tx| Trips { limit: 100 }.read(tx, &session(), 0))?;
    assert_eq!(trips.len(), 1);
    assert!(matches!(
        trips[0].group,
        RecordGroup::Days {
            first: 20_250_131,
            last: 20_250_202
        }
    ));
    assert_eq!(trips[0].count, 3);
    assert_eq!(trips[0].latitude, Some(34.69));
    assert_grid_matches(&catalog, &session(), &trips)?;
    let hidden = catalog.read(|tx| Trips { limit: 100 }.read(tx, &closed(), 0))?;
    assert!(hidden.is_empty());
    Ok(())
}

#[test]
fn a_map_joins_both_sides_of_the_date_line() -> Test {
    let catalog = library(assets(&[
        (Some(0.), Some((0.5, 179.9))),
        (Some(1.), Some((0.5, 180.))),
        (Some(2.), Some((0.5, -179.9))),
        (Some(3.), Some((0.5, 170.))),
    ]))?;
    let clusters = catalog.read(|tx| map(0.5, 180., 2.).read(tx, &session(), 0))?;
    assert_eq!(clusters.iter().map(|group| group.count).sum::<u32>(), 3);
    assert_grid_matches(&catalog, &session(), &clusters)?;
    let nearby = RecordGroup::Nearby {
        latitude: 0.5,
        longitude: 179.995,
    };
    assert_eq!(page(&catalog, &session(), within(nearby))?.tiles.len(), 1);
    Ok(())
}

fn album(id: &str) -> AlbumKey {
    AlbumKey {
        provider: Provider::Apple,
        scope: "apple".into(),
        album_id: id.into(),
    }
}

fn pins(catalog: &Catalog, session: &SessionSnapshot) -> Result<Vec<PinnedAlbum>, StoreError> {
    let keys = vec![album("kept"), album("deleted")];
    catalog.read(|tx| PinnedAlbums { keys }.read(tx, session, 0))
}

fn list_kept(catalog: &Catalog, access: ScanAccess, members: &[&AssetKey]) -> Test {
    let members = members.iter().map(|key| key.asset_id.clone());
    let members = members.collect::<Vec<_>>();
    catalog.write(|tx| {
        let scope = tx.scope(Provider::Apple, "apple")?;
        tx.put_album_scope(scope, access, &Vec::<String>::new())?;
        let kept = tx.put_album(scope, "kept", 0, "Kept", &AlbumPermissions::default())?;
        tx.put_members(kept, 0, &members)
    })?;
    Ok(())
}

#[test]
fn only_a_complete_listing_proves_that_a_pinned_album_is_gone() -> Test {
    let assets = assets(&[(Some(0.), None)]);
    let key = assets[0].key.clone();
    let catalog = library(assets)?;
    let gone = |session: &SessionSnapshot| -> Result<Vec<bool>, StoreError> {
        Ok(pins(&catalog, session)?
            .iter()
            .map(|pin| pin.gone)
            .collect())
    };
    assert_eq!(gone(&session())?, [false, false]);
    list_kept(&catalog, ScanAccess::Limited, &[&key])?;
    assert_eq!(gone(&session())?, [false, false]);
    list_kept(&catalog, ScanAccess::Full, &[&key])?;
    assert_eq!(gone(&session())?, [false, true]);
    let unverified = SessionSnapshot {
        albums: std::sync::Arc::default(),
        ..session()
    };
    assert_eq!(gone(&unverified)?, [false, false]);
    assert_eq!(gone(&closed())?, [false, false]);
    Ok(())
}

#[test]
fn a_pinned_album_says_nothing_while_it_shows_no_photo() -> Test {
    let assets = assets(&[(Some(0.), None), (Some(1.), None)]);
    let (key, other) = (assets[0].key.clone(), assets[1].key.clone());
    let catalog = library(assets)?;
    list_kept(&catalog, ScanAccess::Full, &[&key])?;
    let shown = |session: &SessionSnapshot| -> Result<_, StoreError> {
        let album = pins(&catalog, session)?.remove(0).album;
        Ok(album.map(|album| {
            let cover = album.cover.map(|cover| cover.key);
            (album.title, album.visible_count, cover)
        }))
    };
    let everything = Some(("Kept".to_string(), 1, Some(key.clone())));
    assert_eq!(shown(&session())?, everything);
    assert_eq!(shown(&closed())?, None);
    let protect =
        |is_protected| catalog.write(|tx| tx.fixture_block(&key, is_protected, is_protected));
    protect(true)?;
    assert_eq!(shown(&session())?, None);
    protect(false)?;
    assert_eq!(shown(&session())?, everything);
    list_kept(&catalog, ScanAccess::Full, &[&key, &other])?;
    protect(true)?;
    assert_eq!(
        shown(&session())?,
        Some(("Kept".to_string(), 1, Some(other)))
    );
    Ok(())
}

#[test]
fn group_requests_are_bounded() -> Test {
    let catalog = library(assets(&[(Some(0.), Some(TOKYO))]))?;
    let key = |index: usize| AssetKey {
        provider: Provider::Apple,
        scope: "apple".into(),
        asset_id: index.to_string(),
    };
    for count in [0, 101] {
        let keys = (0..count).map(key).collect();
        assert!(
            catalog
                .read(|tx| AssetTiles { keys }.read(tx, &session(), 0))
                .is_err()
        );
        let ids = (0..count).map(|id| i64::try_from(id).unwrap_or_default());
        let group = RecordGroup::Assets { ids: ids.collect() };
        assert!(page(&catalog, &session(), within(group)).is_err());
    }
    assert!(
        catalog
            .read(|tx| map(0., 0., f64::NAN).read(tx, &session(), 0))
            .is_err()
    );
    catalog.read(|tx| {
        for count in [0, 51] {
            let keys = (0..count)
                .map(|index: usize| album(&index.to_string()))
                .collect();
            assert!(PinnedAlbums { keys }.read(tx, &session(), 0).is_err());
        }
        for limit in [0, 61] {
            assert!(RecentDays { limit }.read(tx, &session(), 0).is_err());
        }
        for limit in [0, 101] {
            assert!(Trips { limit }.read(tx, &session(), 0).is_err());
        }
        Ok(())
    })?;
    for group in [
        RecordGroup::MapCell {
            level: 3,
            row: 0,
            column: 8,
        },
        RecordGroup::Nearby {
            latitude: 91.,
            longitude: 0.,
        },
    ] {
        assert!(page(&catalog, &session(), within(group)).is_err());
    }
    Ok(())
}

#[test]
#[ignore = "manual scaling measurement"]
fn groups_of_a_large_library_stay_quick() -> Test {
    use std::{io::Write, time::Instant};
    let photos: Vec<_> = (0..100_000_u32)
        .map(|n| {
            let (north, east) = (f64::from(n * 7919 % 1000), f64::from(n * 4729 % 1000));
            let place = if n % 50 < 40 {
                (35.5 + north / 5000., 139.5 + east / 5000.)
            } else {
                (north / 10. - 40., east / 3. - 170.)
            };
            (Some(-f64::from(n) / 27.), Some(place))
        })
        .collect();
    let catalog = library(assets(&photos))?;
    let session = session();
    catalog.read(|tx| {
        let report = |name: &str, started: Instant, rows: usize| {
            let _ = writeln!(
                std::io::stderr(),
                "{name}: {rows} in {:?}",
                started.elapsed()
            );
        };
        let started = Instant::now();
        let trips = Trips { limit: 100 }.read(tx, &session, 0)?;
        report("trips", started, trips.len());
        let started = Instant::now();
        let days = RecentDays { limit: 12 }.read(tx, &session, 0)?;
        report("days", started, days.len());
        for span in [360., 10., 0.5, 0.01, 360.] {
            let started = Instant::now();
            let clusters = map(35.6, 139.6, span).read(tx, &session, 0)?;
            report(&format!("map {span}"), started, clusters.len());
            let started = Instant::now();
            let layout = GalleryLayout {
                spec: within(clusters[0].group.clone()),
                grouping: Grouping::All,
            }
            .read(tx, &session, 0)?;
            report("layout of a cluster", started, layout.total as usize);
        }
        Ok(())
    })?;
    Ok(())
}
