use super::queries::{page, session};
use std::sync::Arc;
use suwop_core::{
    albums::{AlbumKey, AlbumPermissions, CollectionKind, StoredCollection},
    browser::{BrowserOptions, PhotoSort},
    domain::{
        AppleVisibility, AssetKey, LibrarySnapshot, PhotoResource, Provider, ResourceRole,
        ScanAccess, StoredAsset,
    },
    metadata::{AssetMetadata, AssetMetadataEntry, AssetPerson, MediaKind},
    query::*,
    session::SessionSnapshot,
    synthetic,
};
use suwop_repository::{ScopeId, Upsert, fixture::CatalogFixture, model::ImmichVisibility};

type Test = Result<(), Box<dyn std::error::Error>>;
const DAY: f64 = 86_400.;
const NOW: f64 = 1_700_000_000.;

pub(super) fn photo(name: &str, days_ago: f64) -> StoredAsset {
    let provider = if name.starts_with('a') {
        Provider::Apple
    } else {
        Provider::Immich
    };
    let mut asset = synthetic::gallery_batch(0, 1).remove(0);
    asset.key = AssetKey {
        provider,
        scope: scope(provider).into(),
        asset_id: name.into(),
    };
    asset.name = format!("{name}.jpg");
    asset.captured_at = Some(NOW - days_ago * DAY);
    asset.is_favorite = false;
    asset.apple_visibility = AppleVisibility::Visible;
    asset.immich_visibility = (provider == Provider::Immich).then_some(ImmichVisibility::Timeline);
    let number = name[1..].parse::<u8>().unwrap_or_default();
    asset.resources = vec![PhotoResource {
        id: name.into(),
        name: asset.name.clone(),
        role: ResourceRole::Image,
        sha1: Some(format!("{number:02x}").repeat(20)),
        bytes: Some(9),
    }];
    asset
}

fn scope(provider: Provider) -> &'static str {
    if provider == Provider::Apple {
        "apple"
    } else {
        "immich"
    }
}

/// Photos of the same number are copies of each other.
pub(super) struct Library {
    pub(super) catalog: Arc<Catalog>,
}

impl Library {
    pub(super) fn new(photos: &[StoredAsset]) -> Result<Self, Box<dyn std::error::Error>> {
        let snapshot = |provider| LibrarySnapshot {
            provider,
            scope: scope(provider).into(),
            assets: photos
                .iter()
                .filter(|photo| photo.key.provider == provider)
                .cloned()
                .collect(),
            access: ScanAccess::Full,
            scanned_at: Some(NOW),
        };
        Ok(Self {
            catalog: CatalogFixture::new()
                .snapshot(snapshot(Provider::Apple))
                .snapshot(snapshot(Provider::Immich))
                .build()?,
        })
    }

    pub(super) fn say(&self, name: &str, metadata: AssetMetadata) -> Test {
        let entry = AssetMetadataEntry {
            key: photo(name, 0.).key,
            metadata,
        };
        self.catalog.write(|tx| tx.put_metadata(&[entry]))?;
        Ok(())
    }

    /// The names in the order of the window, which is also walked in pages and by position.
    pub(super) fn shown(
        &self,
        session: &SessionSnapshot,
        spec: &BrowserOptions,
    ) -> Result<Vec<String>, Box<dyn std::error::Error>> {
        let tiles = page(&self.catalog, session, spec.clone())?.tiles;
        self.catalog.read(|tx| {
            for (index, tile) in (0..).zip(&tiles) {
                let position = PositionOf {
                    spec: spec.clone(),
                    grouping: Grouping::All,
                    cursor: tile.cursor.clone(),
                    anchors: vec![],
                }
                .read(tx, session, 0)?;
                assert_eq!(position.index, index);
                let next = GalleryPage {
                    spec: spec.clone(),
                    grouping: Grouping::All,
                    anchor: tile.cursor.clone(),
                    section: None,
                    skip: 1,
                    limit: 1,
                }
                .read(tx, session, 0)?;
                assert_eq!(
                    next.tiles.first().map(|tile| tile.id),
                    tiles.get(index as usize + 1).map(|tile| tile.id)
                );
            }
            Ok(())
        })?;
        Ok(tiles
            .into_iter()
            .map(|tile| tile.preview.key.asset_id)
            .collect())
    }
}

pub(super) fn both() -> SessionSnapshot {
    SessionSnapshot {
        albums: vec![
            (Provider::Apple, "apple".into(), ScanAccess::Full),
            (Provider::Immich, "immich".into(), ScanAccess::Full),
        ]
        .into(),
        ..session()
    }
}

pub(super) fn before_the_grant() -> SessionSnapshot {
    SessionSnapshot {
        apple_ok: false,
        ..both()
    }
}

pub(super) fn when(conditions: PhotoConditions) -> BrowserOptions {
    BrowserOptions {
        conditions: Some(conditions),
        ..Default::default()
    }
}

fn person(id: &str) -> AssetPerson {
    AssetPerson {
        id: id.into(),
        name: format!("person {id}"),
    }
}

fn key(scope: &str, id: &str) -> PersonKey {
    PersonKey {
        scope: scope.into(),
        id: id.into(),
    }
}

fn kinds(kinds: &[MediaKind]) -> AssetMetadata {
    AssetMetadata {
        kinds: kinds.to_vec(),
        ..Default::default()
    }
}

#[test]
fn values_of_a_list_are_alternatives_and_fields_combine() -> Test {
    use MediaKind::{Panoramas, Portraits, Screenshots, Videos};
    let mut favorite = photo("a1", 1.);
    favorite.is_favorite = true;
    let mut video = photo("a4", 4.);
    video.resources[0].role = ResourceRole::Video;
    let library = Library::new(&[favorite, photo("a2", 2.), photo("a3", 3.), video])?;
    library.say("a1", kinds(&[Screenshots]))?;
    library.say(
        "a2",
        AssetMetadata {
            rating: Some(4),
            is_edited: Some(true),
            ..kinds(&[Panoramas])
        },
    )?;
    library.say(
        "a3",
        AssetMetadata {
            rating: Some(2),
            ..kinds(&[Portraits])
        },
    )?;
    let shown = |conditions| library.shown(&both(), &when(conditions));
    let all = PhotoConditions::default;
    assert_eq!(shown(all())?, ["a1", "a2", "a3", "a4"]);
    let of = |kinds: &[MediaKind]| PhotoConditions {
        kinds: kinds.to_vec(),
        ..Default::default()
    };
    assert_eq!(shown(of(&[Screenshots, Panoramas]))?, ["a1", "a2"]);
    assert_eq!(shown(of(&[MediaKind::Photos]))?, ["a1", "a2", "a3"]);
    assert_eq!(shown(of(&[Videos, Portraits]))?, ["a3", "a4"]);
    assert_eq!(shown(of(&[MediaKind::Hdr]))?, [""; 0]);
    let rated = |ratings: &[u8]| PhotoConditions {
        ratings: ratings.to_vec(),
        ..Default::default()
    };
    assert_eq!(shown(rated(&[0]))?, ["a1", "a4"]);
    assert_eq!(shown(rated(&[0, 2]))?, ["a1", "a3", "a4"]);
    let least = |stars| PhotoConditions {
        minimum_rating: Some(stars),
        ..Default::default()
    };
    assert_eq!(shown(least(3))?, ["a2"]);
    assert_eq!(shown(least(0))?.len(), 4);
    let edited = |edited| PhotoConditions {
        edited: Some(edited),
        ..Default::default()
    };
    assert_eq!(shown(edited(true))?, ["a2"]);
    assert_eq!(shown(edited(false))?, ["a1", "a3", "a4"]);
    assert_eq!(
        shown(PhotoConditions {
            favorite: Some(false),
            ..least(1)
        })?,
        ["a2", "a3"]
    );
    let tidy = PhotoConditions {
        hide_screenshots: Some(true),
        ..Default::default()
    };
    assert_eq!(shown(tidy.clone())?, ["a2", "a3", "a4"]);
    assert_eq!(
        shown(PhotoConditions {
            kinds: vec![Screenshots],
            ..tidy
        })?,
        ["a1"]
    );
    assert!(shown(rated(&[6])).is_err());
    Ok(())
}

#[test]
fn every_person_and_keyword_must_be_on_the_photo_but_on_any_copy() -> Test {
    let library = Library::new(&[
        photo("a1", 1.),
        photo("i1", 1.),
        photo("i2", 2.),
        photo("i3", 3.),
    ])?;
    let said = |people: &[&str], words: &[&str]| AssetMetadata {
        people: Some(people.iter().map(|id| person(id)).collect()),
        keywords: Some(words.iter().map(|word| (*word).into()).collect()),
        ..Default::default()
    };
    library.say("a1", said(&["x"], &["Sea"]))?;
    library.say("i1", said(&["y"], &["夏"]))?;
    library.say("i2", said(&["y", "z"], &["夏", "海"]))?;
    library.say("i3", said(&["z"], &["海"]))?;
    let people = |people: Vec<PersonKey>| {
        when(PhotoConditions {
            people,
            ..Default::default()
        })
    };
    let words = |words: &[&str]| {
        when(PhotoConditions {
            keywords: words.iter().map(|word| (*word).into()).collect(),
            ..Default::default()
        })
    };
    let (x, y, z) = (key("apple", "x"), key("immich", "y"), key("immich", "z"));
    let open = both();
    let cases = [
        (people(vec![y.clone()]), vec!["a1", "i2"]),
        (people(vec![y.clone(), z.clone()]), vec!["i2"]),
        (people(vec![x.clone(), y.clone()]), vec!["a1"]),
        (people(vec![x.clone(), z]), vec![]),
        (people(vec![key("immich", "x")]), vec![]),
        (words(&["夏"]), vec!["a1", "i2"]),
        (words(&["夏", " 海 "]), vec!["i2"]),
        (words(&["夏", "sea"]), vec!["a1"]),
        (words(&["夏", "unknown"]), vec![]),
    ];
    for (spec, expected) in cases {
        assert_eq!(
            library.shown(&open, &spec)?,
            expected,
            "{:?}",
            spec.conditions
        );
    }
    let closed = before_the_grant();
    assert_eq!(
        library.shown(&closed, &people(vec![y.clone()]))?,
        ["i1", "i2"]
    );
    for spec in [
        people(vec![x.clone()]),
        people(vec![x, y]),
        words(&["sea"]),
        words(&["夏", "sea"]),
    ] {
        assert_eq!(library.shown(&closed, &spec)?, [""; 0]);
    }
    Ok(())
}

#[test]
fn a_person_without_a_name_is_chosen_by_id() -> Test {
    let library = Library::new(&[photo("a1", 1.), photo("i1", 1.), photo("i2", 2.)])?;
    let unnamed = |id: &str| AssetMetadata {
        people: Some(vec![AssetPerson {
            id: id.into(),
            name: "　".into(),
        }]),
        ..Default::default()
    };
    library.say("a1", unnamed("x"))?;
    library.say("i2", unnamed("y"))?;
    let of = |scope, id| {
        when(PhotoConditions {
            people: vec![key(scope, id)],
            ..Default::default()
        })
    };
    let (x, y) = (of("apple", "x"), of("immich", "y"));
    assert_eq!(library.shown(&both(), &x)?, ["a1"]);
    assert_eq!(library.shown(&both(), &y)?, ["i2"]);
    assert_eq!(library.shown(&before_the_grant(), &x)?, [""; 0]);
    assert_eq!(library.shown(&before_the_grant(), &y)?, ["i2"]);
    let mut hidden = photo("a1", 1.);
    hidden.apple_visibility = AppleVisibility::Hidden;
    library.catalog.write(|tx| {
        tx.fixture_block(&photo("i2", 2.).key, true, true)?;
        let scope: ScopeId = tx.scope(Provider::Apple, "apple")?;
        tx.upsert_assets(scope, &[hidden], Upsert::Verified)
    })?;
    for spec in [x, y] {
        assert_eq!(library.shown(&both(), &spec)?, [""; 0]);
    }
    Ok(())
}

#[test]
fn a_running_scan_answers_conditions_with_the_photos_it_already_saw() -> Test {
    use MediaKind::Screenshots;
    let library = Library::new(&[photo("a1", 1.), photo("a2", 2.), photo("i2", 2.)])?;
    for name in ["a1", "a2"] {
        library.say(
            name,
            AssetMetadata {
                keywords: Some(vec!["海".into()]),
                added_at: Some(NOW),
                ..kinds(&[Screenshots])
            },
        )?;
    }
    let screenshots = when(PhotoConditions {
        kinds: vec![Screenshots],
        ..Default::default()
    });
    let sea = when(PhotoConditions {
        keywords: vec!["海".into()],
        ..Default::default()
    });
    let closed = before_the_grant();
    for spec in [&screenshots, &sea] {
        assert_eq!(library.shown(&closed, spec)?, [""; 0]);
    }
    library.catalog.write(|tx| {
        let scope = tx.scope(Provider::Apple, "apple")?;
        let scan = tx.begin_scan(scope)?;
        tx.scan_batch(scan, &[photo("a1", 1.)], &[])
    })?;
    for spec in [&screenshots, &sea] {
        assert_eq!(library.shown(&closed, spec)?, ["a1"]);
    }
    let plain = when(PhotoConditions {
        hide_screenshots: Some(true),
        ..Default::default()
    });
    assert_eq!(library.shown(&closed, &plain)?, ["i2"]);
    let tally = library.catalog.read(|tx| {
        MediaKindTally {
            spec: BrowserOptions::default(),
        }
        .read(tx, &closed, 0)
    })?;
    let count = |kind| tally.kinds.iter().find(|k| k.kind == kind).map(|k| k.count);
    assert_eq!(
        (count(MediaKind::Photos), count(Screenshots)),
        (Some(2), Some(1))
    );
    Ok(())
}

#[test]
fn photos_are_ordered_and_dated_by_the_time_they_were_added() -> Test {
    let library = Library::new(&[
        photo("a1", 1.),
        photo("a2", 2.),
        photo("a3", 3.),
        photo("i3", 3.),
        photo("i4", 4.),
    ])?;
    let added = |days_ago| AssetMetadata {
        added_at: Some(NOW - days_ago * DAY),
        ..Default::default()
    };
    library.say("a1", added(9.))?;
    library.say("a3", added(5.))?;
    library.say("i3", added(1.))?;
    library.say("i4", added(3.))?;
    let sorted = |sort| BrowserOptions {
        sort,
        ..Default::default()
    };
    let newest = sorted(PhotoSort::AddedNewest);
    assert_eq!(library.shown(&both(), &newest)?, ["i4", "a3", "a1", "a2"]);
    assert_eq!(
        library.shown(&both(), &sorted(PhotoSort::AddedOldest))?,
        ["a1", "a3", "i4", "a2"]
    );
    assert_eq!(library.shown(&before_the_grant(), &newest)?, ["i3", "i4"]);

    let sections = |after| {
        library.catalog.read(|tx| {
            DateSections {
                spec: newest.clone(),
                grouping: Grouping::Days,
                limit: 2,
                after,
            }
            .read(tx, &both(), 0)
        })
    };
    let first = sections(None)?;
    let keys = |page: &SectionPage| page.sections.iter().map(|s| s.key).collect::<Vec<_>>();
    assert_eq!(keys(&first), [Some(20_231_111), Some(20_231_109)]);
    assert_eq!(
        first.sections[0].start.instant,
        Some(NOW - 3. * DAY),
        "the cursor holds the time of addition"
    );
    assert_eq!(keys(&sections(first.next)?), [Some(20_231_105), None]);
    Ok(())
}

#[test]
fn an_album_keeps_its_order_unless_another_one_is_chosen() -> Test {
    use AlbumPhotoOrder::{Newest, Oldest, Original};
    let mut undated = photo("a4", 0.);
    undated.captured_at = None;
    let library = Library::new(&[photo("a1", 1.), photo("a2", 2.), photo("a3", 3.), undated])?;
    library.say("a2", kinds(&[MediaKind::Portraits]))?;
    library.say("a3", kinds(&[MediaKind::Portraits]))?;
    library.catalog.write(|tx| {
        let scope = tx.scope(Provider::Apple, "apple")?;
        tx.put_album_scope(scope, ScanAccess::Full, &Vec::<StoredCollection>::new())?;
        let album = tx.put_album(scope, "trip", 0, "旅行", &AlbumPermissions::default())?;
        let members = ["a2", "a4", "a1", "a3"].map(str::to_owned);
        tx.put_members(album, 0, &members)
    })?;
    let ordered = |album_order, conditions, query: &str| BrowserOptions {
        source: Some(WindowSource::Album(AlbumKey {
            provider: Provider::Apple,
            scope: "apple".into(),
            album_id: "trip".into(),
        })),
        album_order,
        conditions,
        query: query.into(),
        ..Default::default()
    };
    let open = both();
    for (order, expected) in [
        (None, ["a2", "a4", "a1", "a3"]),
        (Some(Original), ["a2", "a4", "a1", "a3"]),
        (Some(Newest), ["a1", "a2", "a3", "a4"]),
        (Some(Oldest), ["a3", "a2", "a1", "a4"]),
    ] {
        assert_eq!(library.shown(&open, &ordered(order, None, ""))?, expected);
    }
    let portraits = PhotoConditions {
        kinds: vec![MediaKind::Portraits],
        ..Default::default()
    };
    let spec = ordered(Some(Oldest), Some(portraits), "");
    assert_eq!(library.shown(&open, &spec)?, ["a3", "a2"]);
    assert_eq!(
        library.shown(&open, &ordered(Some(Newest), None, "a2"))?,
        ["a2"]
    );
    assert_eq!(library.shown(&before_the_grant(), &spec)?, [""; 0]);
    Ok(())
}

fn collection(id: &str, kind: CollectionKind) -> StoredCollection {
    StoredCollection {
        key: AlbumKey {
            provider: Provider::Apple,
            scope: "apple".into(),
            album_id: id.into(),
        },
        title: id.into(),
        kind,
        parent: None,
        children: vec![],
        abilities: vec![],
        date_order: None,
        explanation: None,
        external_url: None,
    }
}

fn add_albums(library: &Library) -> Test {
    library.catalog.write(|tx| {
        let scope = tx.scope(Provider::Apple, "apple")?;
        let collections = [
            collection("own", CollectionKind::Album),
            collection("smart", CollectionKind::Smart),
            collection("folder", CollectionKind::Folder),
        ];
        let permissions = AlbumPermissions::default();
        let member = |name: &str| vec![photo(name, 0.).key];
        let (own, smart, shared) = (member("a1"), member("a2"), member("a3"));
        tx.refresh_albums(
            scope,
            ScanAccess::Full,
            &collections,
            [
                ("own", "beta", &permissions, own.as_slice()),
                ("smart", "Alpha", &permissions, smart.as_slice()),
                ("other", "beta", &permissions, shared.as_slice()),
            ]
            .into_iter(),
        )
    })?;
    Ok(())
}

#[test]
fn albums_are_listed_by_name_with_their_kind_and_found_by_key() -> Test {
    let library = Library::new(&[photo("a1", 1.), photo("a2", 2.), photo("a3", 3.)])?;
    add_albums(&library)?;
    let list = |sort, limit| {
        library.catalog.read(|tx| {
            let mut found = vec![];
            let mut after = None;
            loop {
                let rows = Albums {
                    key: None,
                    after,
                    limit,
                    sort,
                }
                .read(tx, &both(), 0)?;
                let Some(last) = rows.last() else {
                    return Ok(found);
                };
                after = Some(last.cursor.clone());
                found.extend(rows.into_iter().map(|row| (row.key.album_id, row.kind)));
            }
        })
    };
    let own = ("own".to_owned(), Some(CollectionKind::Album));
    let smart = ("smart".to_owned(), Some(CollectionKind::Smart));
    let other = ("other".to_owned(), None);
    let original = vec![own.clone(), smart.clone(), other.clone()];
    assert_eq!(list(None, 1)?, original);
    for limit in [1, 2, 200] {
        assert_eq!(
            list(Some(AlbumListOrder::Name), limit)?,
            [smart.clone(), own.clone(), other.clone()]
        );
    }
    let lookup = |session: &SessionSnapshot, ids: &[&str]| {
        library.catalog.read(|tx| {
            CollectionLookup {
                keys: ids
                    .iter()
                    .map(|id| collection(id, CollectionKind::Album).key)
                    .collect(),
            }
            .read(tx, session, 0)
        })
    };
    let found = lookup(&both(), &["folder", "gone", "own"])?;
    let ids = found.iter().map(|c| c.key.album_id.as_str());
    assert_eq!(ids.collect::<Vec<_>>(), ["folder", "own"]);
    assert!(lookup(&before_the_grant(), &["own"])?.is_empty());
    assert!(lookup(&both(), &["own"; 101]).is_err());
    Ok(())
}

#[test]
fn a_smart_album_does_not_count_as_an_album_of_a_photo() -> Test {
    let library = Library::new(&[
        photo("a1", 1.),
        photo("a2", 2.),
        photo("a4", 4.),
        photo("i1", 1.),
    ])?;
    add_albums(&library)?;
    let loose = when(PhotoConditions {
        without_album: Some(true),
        ..Default::default()
    });
    assert_eq!(library.shown(&both(), &loose)?, ["a2", "a4"]);
    assert_eq!(library.shown(&before_the_grant(), &loose)?, ["i1"]);
    Ok(())
}

#[test]
fn the_count_of_a_kind_is_what_choosing_it_shows() -> Test {
    use MediaKind::{Hdr, Live, Panoramas, Photos, Portraits, Raw, Screenshots, Videos};
    let mut video = photo("i5", 5.);
    video.resources[0].role = ResourceRole::Video;
    let mut raw = photo("a6", 6.);
    raw.resources[0].role = ResourceRole::RawImage;
    let library = Library::new(&[
        photo("a1", 1.),
        photo("a2", 2.),
        photo("i2", 2.),
        photo("i3", 3.),
        photo("i4", 4.),
        video,
        raw,
    ])?;
    library.say("a1", kinds(&[Screenshots]))?;
    library.say("a2", kinds(&[Portraits]))?;
    library.say("i2", kinds(&[Hdr]))?;
    library.say("i3", kinds(&[Panoramas, Hdr]))?;
    library.say("i5", kinds(&[Screenshots]))?;
    let edited = |of: &[MediaKind]| AssetMetadata {
        is_edited: Some(true),
        ..kinds(of)
    };
    library.say("i4", edited(&[Screenshots, Hdr]))?;
    library.say("a6", edited(&[Screenshots]))?;
    let mut hidden_from_photos = 0;
    for session in [both(), before_the_grant()] {
        for chosen in [vec![], vec![Hdr], vec![Screenshots, Portraits]] {
            for hide in [None, Some(false), Some(true)] {
                for (query, edited) in [("", None), ("i", None), ("", Some(true))] {
                    let choose = |kinds: Vec<MediaKind>, hide| BrowserOptions {
                        query: query.into(),
                        ..when(PhotoConditions {
                            kinds,
                            edited,
                            hide_screenshots: hide,
                            ..Default::default()
                        })
                    };
                    let count = |hide| {
                        let spec = choose(chosen.clone(), hide);
                        library
                            .catalog
                            .read(|tx| MediaKindTally { spec }.read(tx, &session, 0))
                            .map(|tally| tally.kinds)
                    };
                    let tally = count(hide)?;
                    assert!(tally.iter().all(|kind| kind.count > 0));
                    let of = |tally: &[MediaKindCount], kind| {
                        let found = tally.iter().find(|count| count.kind == kind);
                        found.map_or(0, |count| count.count as usize)
                    };
                    let still_hides = hide.filter(|_| !chosen.contains(&Screenshots));
                    for kind in [Photos, Videos, Live, Raw, Screenshots, Portraits, Hdr] {
                        let shown = library.shown(&session, &choose(vec![kind], still_hides))?;
                        assert_eq!(of(&tally, kind), shown.len(), "{kind:?} {hide:?}");
                    }
                    hidden_from_photos += of(&count(None)?, Photos) - of(&tally, Photos);
                }
            }
        }
    }
    assert!(hidden_from_photos > 0);
    Ok(())
}

#[test]
fn a_window_is_laid_out_again_only_when_its_own_conditions_change() -> Test {
    let library = Library::new(&[photo("a1", 1.), photo("a2", 2.)])?;
    let screenshots = when(PhotoConditions {
        kinds: vec![MediaKind::Screenshots],
        ..Default::default()
    });
    let sea = when(PhotoConditions {
        keywords: vec!["海".into()],
        ..Default::default()
    });
    let by_addition = BrowserOptions {
        sort: PhotoSort::AddedNewest,
        ..Default::default()
    };
    let loose = when(PhotoConditions {
        without_album: Some(true),
        ..Default::default()
    });
    let specs = [
        BrowserOptions::default(),
        screenshots,
        sea,
        by_addition,
        loose,
    ];
    let check = |change: &dyn Fn() -> Test, expected: [bool; 5]| -> Test {
        let since = library.catalog.snapshot(|_, seq| Ok(seq.0))?;
        change()?;
        for (spec, expected) in specs.iter().zip(expected) {
            let delta = WindowDelta {
                spec: spec.clone(),
                grouping: Grouping::All,
                since,
                visible: vec![1, 2],
            }
            .read(&library.catalog, &both())?;
            let relaid = matches!(delta, WindowDeltaReply::Layout { .. });
            assert_eq!(relaid, expected, "{spec:?}");
        }
        Ok(())
    };
    let edited = AssetMetadata {
        is_edited: Some(true),
        ..Default::default()
    };
    let shot = AssetMetadata {
        kinds: vec![MediaKind::Screenshots],
        ..edited.clone()
    };
    let tagged = AssetMetadata {
        keywords: Some(vec!["海".into()]),
        ..shot.clone()
    };
    let dated = AssetMetadata {
        added_at: Some(NOW),
        ..tagged.clone()
    };
    check(
        &|| library.say("a1", edited.clone()),
        [false, false, true, false, false],
    )?;
    check(
        &|| library.say("a1", shot.clone()),
        [false, true, true, false, false],
    )?;
    check(
        &|| library.say("a1", tagged.clone()),
        [false, false, true, false, false],
    )?;
    check(
        &|| library.say("a1", dated.clone()),
        [false, false, true, true, false],
    )?;
    check(&|| add_albums(&library), [false, false, false, false, true])?;
    Ok(())
}

#[test]
fn a_photo_that_is_protected_later_meets_no_condition() -> Test {
    let library = Library::new(&[photo("a1", 1.), photo("i2", 2.)])?;
    for name in ["a1", "i2"] {
        library.say(
            name,
            AssetMetadata {
                keywords: Some(vec!["海".into()]),
                ..kinds(&[MediaKind::Screenshots])
            },
        )?;
    }
    let mut hidden = photo("a1", 1.);
    hidden.apple_visibility = AppleVisibility::Hidden;
    library.catalog.write(|tx| {
        tx.fixture_block(&photo("i2", 2.).key, true, true)?;
        let scope: ScopeId = tx.scope(Provider::Apple, "apple")?;
        tx.upsert_assets(scope, &[hidden], Upsert::Verified)
    })?;
    for conditions in [
        PhotoConditions {
            kinds: vec![MediaKind::Screenshots],
            ..Default::default()
        },
        PhotoConditions {
            keywords: vec!["海".into()],
            ..Default::default()
        },
        PhotoConditions {
            without_album: Some(true),
            ..Default::default()
        },
    ] {
        assert_eq!(library.shown(&both(), &when(conditions))?, [""; 0]);
    }
    let tally = library.catalog.read(|tx| {
        MediaKindTally {
            spec: BrowserOptions::default(),
        }
        .read(tx, &both(), 0)
    })?;
    assert_eq!(tally.kinds, [] as [MediaKindCount; 0]);
    Ok(())
}
