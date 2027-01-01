use suwop_core::{
    albums::{AlbumKey, AlbumPermissions},
    browser::{BrowserOptions, GalleryDestinationKey, PhotoFilter, PhotoSort},
    domain::{Presence, Provider, ScanAccess},
    query::*,
    session::SessionSnapshot,
    synthetic,
};
use suwop_repository::{CommitError, Upsert, fixture::CatalogFixture};
type Test = Result<(), Box<dyn std::error::Error>>;
pub(super) fn session() -> SessionSnapshot {
    SessionSnapshot {
        albums: vec![(Provider::Apple, "apple".into(), ScanAccess::Full)].into(),
        current: 7,
        full: 7,
        ready: true,
        apple_ok: true,
        ..Default::default()
    }
}
fn album_key() -> AlbumKey {
    AlbumKey {
        provider: Provider::Apple,
        scope: "apple".into(),
        album_id: "a".into(),
    }
}
fn album_spec(picker: bool) -> BrowserOptions {
    BrowserOptions {
        source: Some(if picker {
            WindowSource::AlbumCandidates(album_key())
        } else {
            WindowSource::Album(album_key())
        }),
        ..Default::default()
    }
}
pub(super) fn page(
    c: &Catalog,
    s: &SessionSnapshot,
    spec: BrowserOptions,
) -> Result<TilePage, StoreError> {
    c.snapshot(|tx, seq| {
        let grouping = Grouping::All;
        let layout = GalleryLayout {
            spec: spec.clone(),
            grouping,
        }
        .read(tx, s, seq.0)?;
        let sections = DateSections {
            spec: spec.clone(),
            grouping,
            limit: 1,
            after: None,
        }
        .read(tx, s, seq.0)?;
        let Some(first) = sections.sections.first() else {
            assert_eq!(layout.total, 0);
            return Ok(TilePage {
                seq: seq.0,
                tiles: vec![],
            });
        };
        let rows = GalleryPage {
            spec,
            grouping,
            anchor: first.start.clone(),
            section: None,
            skip: 0,
            limit: 512,
        }
        .read(tx, s, seq.0)?;
        assert_eq!(rows.tiles.len(), layout.total as usize);
        Ok(rows)
    })
}
fn check_album_access(c: &Catalog) -> Test {
    let unverified = SessionSnapshot {
        albums: std::sync::Arc::default(),
        ..session()
    };
    for picker in [false, true] {
        assert!(page(c, &unverified, album_spec(picker))?.tiles.is_empty());
    }
    c.read(|tx| {
        let albums = Albums {
            key: None,
            after: None,
            limit: 1,
            sort: None,
        }
        .read(tx, &unverified, 0)?;
        assert_eq!(albums[0].title, "One");
        assert!(!albums[0].permissions.add);
        assert_eq!(
            PhotoDetail { id: 1 }.read(tx, &unverified, 0)?.albums,
            [] as [AlbumKey; 0]
        );
        Ok(())
    })?;
    let limited = SessionSnapshot {
        albums: vec![(Provider::Apple, "apple".into(), ScanAccess::Limited)].into(),
        ..session()
    };
    assert_eq!(page(c, &limited, album_spec(false))?.tiles.len(), 2);
    assert!(page(c, &limited, album_spec(true))?.tiles.is_empty());
    Ok(())
}

fn check_physical_hits(c: &Catalog) -> Test {
    let hits = |limit| {
        c.read(|tx| {
            SemanticHits {
                model_key: "fixture".into(),
                vector: vec![1., 0.],
                limit,
                spec: None,
            }
            .read(tx, &session(), 0)
        })
    };
    assert!(hits(0).is_err() && hits(101).is_err());
    assert_eq!(hits(1)?.len(), 1);
    let all = hits(100)?;
    assert_eq!(all.len(), 4);
    assert_eq!(all[0].tile.id, all[2].tile.id);
    assert_ne!(all[0].asset, all[2].asset);
    Ok(())
}

#[test]
fn album_order_picker_and_semantic_results_keep_physical_keys() -> Test {
    let mut snapshot = synthetic::generate(246, 20).snapshots.remove(0);
    snapshot.assets.truncate(4);
    let mut copy = snapshot.assets[0].clone();
    copy.key = snapshot.assets[2].key.clone();
    snapshot.assets[2] = copy.clone();
    let ids: Vec<_> = snapshot
        .assets
        .iter()
        .map(|a| a.key.asset_id.clone())
        .collect();
    let c = CatalogFixture::new().snapshot(snapshot).build()?;
    c.write(|tx| {
        let scope = tx.scope(Provider::Apple, "apple")?;
        tx.put_album_scope(scope, ScanAccess::Full, &Vec::<String>::new())?;
        let album = tx.put_album(
            scope,
            "a",
            0,
            "One",
            &AlbumPermissions {
                add: true,
                ..Default::default()
            },
        )?;
        tx.put_members(album, 0, &[ids[1].clone(), ids[0].clone()])?;
        tx.seed_hits(4)
    })?;
    check_album_access(&c)?;
    let s = session();
    let rows = page(&c, &s, album_spec(true))?;
    assert_eq!(rows.tiles.len(), 2);
    assert!(
        rows.tiles
            .iter()
            .any(|t| t.candidate.as_ref() == Some(&copy.key))
    );
    assert!(
        page(
            &c,
            &SessionSnapshot {
                full: 0,
                ..session()
            },
            album_spec(true)
        )?
        .tiles
        .is_empty()
    );
    let seq = c.seq().0;
    c.write(|tx| tx.put_members(1, 2, &ids[2..3]))?;
    assert!(matches!(
        SelectionWrite::SelectAll {
            spec: album_spec(true),
            seq
        }
        .apply(&c, &s),
        Err(CommitError::Rejected(StoreError::Stale))
    ));
    let rows = page(&c, &s, album_spec(false))?;
    assert_eq!(
        rows.tiles[0].candidate.as_ref().map(|k| &k.asset_id),
        Some(&ids[1])
    );
    assert_eq!(rows.tiles.iter().map(|t| t.id).collect::<Vec<_>>(), [2, 1]);
    assert_eq!(page(&c, &s, album_spec(true))?.tiles.len(), 1);
    c.read(|tx| {
        let albums = Albums {
            key: None,
            after: None,
            limit: 200,
            sort: None,
        }
        .read(tx, &s, 0)?;
        assert_eq!(
            (albums[0].visible_count, albums[0].title.as_str()),
            (2, "One")
        );
        assert_eq!(
            albums[0].cover.as_ref().map(|p| &p.key.asset_id),
            Some(&ids[1])
        );
        let info = PhotoDetail { id: 1 }.read(tx, &s, 0)?;
        assert_eq!(info.albums, [album_key()]);
        assert_eq!(info.members.len(), 2);
        Ok(())
    })?;
    check_physical_hits(&c)
}
#[test]
fn closed_gate_removes_apple_only_fields_and_text() -> Test {
    let mut data = synthetic::generate(246, 20);
    let mut apple = data.snapshots.remove(0);
    let mut remote = data.snapshots.remove(0);
    apple.assets.truncate(2);
    remote.assets.truncate(1);
    apple.assets[0].name = "secret-apple".into();
    apple.assets[0].is_favorite = true;
    apple.assets[1].is_favorite = false;
    remote.assets[0].name = "remote-name".into();
    remote.assets[0].is_favorite = false;
    let hidden = apple.assets[0].key.clone();
    let shown = remote.assets[0].key.clone();
    let c = CatalogFixture::new()
        .snapshot(apple)
        .snapshot(remote)
        .build()?;
    c.write(|tx| {
        tx.set_description(&shown, Some("public note"))?;
        tx.set_description(&hidden, Some("private note"))?;
        tx.seed_hits(3)
    })?;
    let closed = SessionSnapshot {
        apple_ok: false,
        current: 2,
        full: 2,
        ..session()
    };
    let search = BrowserOptions {
        query: "secret-APPLE".into(),
        ..Default::default()
    };
    assert_eq!(page(&c, &session(), search.clone())?.tiles.len(), 1);
    assert!(page(&c, &closed, search)?.tiles.is_empty());
    let favorites = BrowserOptions {
        filter: PhotoFilter::Favorites,
        ..Default::default()
    };
    assert!(page(&c, &closed, favorites)?.tiles.is_empty());
    let tiles = page(&c, &closed, BrowserOptions::default())?.tiles;
    assert_eq!(tiles.len(), 1);
    assert_eq!(tiles[0].member_count, 1);
    assert_eq!(tiles[0].badges & 1, 0);
    assert_eq!(tiles[0].preview.key, shown);
    c.read(|tx| {
        let counts = GalleryLayout {
            spec: BrowserOptions::default(),
            grouping: Grouping::All,
        }
        .read(tx, &closed, 0)?
        .counts;
        assert_eq!((counts.total, counts.favorites), (1, 0));
        let id = tiles[0].id;
        let detail = PhotoDetail { id }.read(tx, &closed, 0)?;
        assert_eq!(detail.members.len(), 1);
        assert_eq!(detail.description, "public note");
        let hits = SemanticHits {
            model_key: "fixture".into(),
            vector: vec![1., 0.],
            limit: 3,
            spec: None,
        }
        .read(tx, &closed, 0)?;
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].asset, shown);
        assert_eq!(detail.members[0].name, "remote-name");
        assert!(!serde_json::to_string(&detail)?.contains("secret-apple"));
        assert_eq!(detail.preview_choices.len(), 1);
        assert_eq!(detail.metadata_targets.len(), 1);
        assert_eq!(detail.editing_targets.len(), 1);
        assert_eq!(PhotoDetail { id }.read(tx, &session(), 0)?.members.len(), 2);
        assert!(
            AssetRecord { key: hidden }
                .read(tx, &closed, 0)?
                .asset
                .is_none()
        );
        assert_eq!(
            AssetRecord { key: shown.clone() }
                .read(tx, &closed, 0)?
                .asset
                .map(|a| a.key),
            Some(shown)
        );
        assert_eq!(
            LibrarySummary {}
                .read(tx, &closed, 0)?
                .scopes
                .iter()
                .map(|v| v.count)
                .sum::<u32>(),
            1
        );
        Ok(())
    })?;
    Ok(())
}
#[test]
fn another_filter_keeps_only_the_selected_photos_it_shows() -> Test {
    let c = Catalog::open_temp()?;
    let mut batch = synthetic::gallery_batch(0, 5);
    for (place, asset) in batch.iter_mut().enumerate() {
        asset.is_favorite = place < 2;
    }
    c.write(|tx| {
        tx.set_apple_gate(true)?;
        let scope = tx.scope(Provider::Apple, "apple")?;
        tx.upsert_assets(scope, &batch, Upsert::Verified)
    })?;
    let s = session();
    let ids = |filter, selected: bool| -> Result<Vec<i64>, Box<dyn std::error::Error>> {
        let spec = BrowserOptions {
            filter,
            ..Default::default()
        };
        let tiles = page(&c, &s, spec)?.tiles;
        Ok(tiles
            .iter()
            .filter(|t| t.selected || !selected)
            .map(|t| t.id)
            .collect())
    };
    let keep = |filter| {
        SelectionWrite::KeepShown {
            spec: BrowserOptions {
                filter,
                ..Default::default()
            },
        }
        .apply(&c, &s)
    };
    let favorites = ids(PhotoFilter::Favorites, false)?;
    let mut all = ids(PhotoFilter::All, false)?;
    all.retain(|id| !favorites.contains(id));
    SelectionWrite::Select {
        ids: vec![favorites[0], all[0]],
        selected: true,
    }
    .apply(&c, &s)?;
    assert_eq!(ids(PhotoFilter::All, true)?.len(), 2);

    keep(PhotoFilter::Favorites)?;
    assert_eq!(ids(PhotoFilter::All, true)?, [favorites[0]]);

    keep(PhotoFilter::All)?;
    assert_eq!(ids(PhotoFilter::All, true)?, [favorites[0]]);

    keep(PhotoFilter::Videos)?;
    assert_eq!(ids(PhotoFilter::All, true)?, [0_i64; 0]);
    Ok(())
}
#[test]
fn delayed_selection_uses_only_changes_affecting_the_window() -> Test {
    let c = Catalog::open_temp()?;
    let mut batch = synthetic::gallery_batch(0, 5);
    let scope = c
        .write(|tx| {
            tx.set_apple_gate(true)?;
            let scope = tx.scope(Provider::Apple, "apple")?;
            tx.upsert_assets(scope, &batch, Upsert::Verified)?;
            Ok(scope)
        })?
        .value;
    let s = session();
    let seq = c.seq().0;
    let rows = page(&c, &s, BrowserOptions::default())?.tiles;
    let range = SelectionWrite::SelectRange {
        spec: BrowserOptions::default(),
        seq,
        from: rows[1].cursor.clone(),
        to: rows[3].cursor.clone(),
    };
    range.apply(&c, &s)?;
    let counts = || c.read(|tx| SelectionSummary {}.read(tx, &s, 0));
    assert_eq!(counts()?.assets, 3);
    SelectionWrite::ClearSelection.apply(&c, &s)?;
    batch[0].is_favorite = !batch[0].is_favorite;
    c.write(|tx| tx.upsert_assets(scope, &batch[..1], Upsert::Verified))?;
    let all = SelectionWrite::SelectAll {
        spec: BrowserOptions::default(),
        seq,
    };
    let favorites = SelectionWrite::SelectAll {
        spec: BrowserOptions {
            filter: PhotoFilter::Favorites,
            ..Default::default()
        },
        seq,
    };
    assert!(matches!(
        favorites.apply(&c, &s),
        Err(CommitError::Rejected(StoreError::Stale))
    ));
    assert_eq!(counts()?.assets, 0);
    all.apply(&c, &s)?;
    assert_eq!(counts()?.photos, 5);
    assert!(
        page(&c, &s, BrowserOptions::default())?
            .tiles
            .iter()
            .all(|t| t.selected)
    );
    SelectionWrite::Select {
        ids: vec![1],
        selected: false,
    }
    .apply(&c, &s)?;
    assert_eq!(counts()?.photos, 4);
    c.write(|tx| tx.remove_assets(&[batch[2].key.clone()]))?;
    for write in [&all, &range] {
        assert!(matches!(
            write.apply(&c, &s),
            Err(CommitError::Rejected(StoreError::Stale))
        ));
    }
    assert_eq!(counts()?.assets, 3);
    let neighbors = c.read(|tx| {
        ViewerPage {
            spec: BrowserOptions::default(),
            cursor: rows[2].cursor.clone(),
            before: 1,
            after: 1,
        }
        .read(tx, &s, 0)
    })?;
    assert_eq!(
        neighbors.items.iter().map(|v| v.id).collect::<Vec<_>>(),
        [2, 4]
    );
    Ok(())
}

#[test]
fn receipt_identity_targets_and_histories_are_library_scoped() -> Test {
    let data = synthetic::generate(246, 200);
    let c = CatalogFixture::new()
        .snapshot(data.snapshots[0].clone())
        .snapshot(data.snapshots[1].clone())
        .receipt(data.receipts[0].clone())
        .receipt(data.receipts[1].clone())
        .build()?;
    let s = SessionSnapshot {
        immich: Some((
            "other".into(),
            suwop_core::immich::Version {
                major: 3,
                minor: 3,
                patch: 3,
            },
        )),
        ..session()
    };
    let record = &data.metadata_operations[0];
    c.persist_stage(record, None)?.authorize(record)?;
    c.read(|tx| {
        assert!(
            JournalPage {
                family: HistoryFamily::Metadata,
                after: None,
                limit: 1
            }
            .read(tx, &s, 0)?
            .is_empty()
        );
        Ok(())
    })?;
    c.write(|tx| tx.grant_presentation(tx.read().asset_pk(&record.keys[0])?, true))?;
    c.read(|tx| {
        let targets = TransferTargets {}.read(tx, &s, 0)?;
        assert_eq!(targets.len(), 3);
        assert!(
            targets
                .iter()
                .any(|t| t.provider == Provider::Apple && t.accepts_move)
        );
        let first = Receipts {
            after: None,
            limit: 1,
        }
        .read(tx, &s, 0)?
        .remove(0);
        let second = Receipts {
            after: Some(ReceiptCursor {
                id: first.id.clone(),
                created_at: first.created_at,
            }),
            limit: 1,
        }
        .read(tx, &s, 0)?
        .remove(0);
        assert_ne!(first.id, second.id);
        for r in [first, second] {
            let info = ReceiptDetail { id: r.id.clone() }.read(tx, &s, 0)?;
            assert_eq!(info.receipt.map(|x| x.id), Some(r.id));
            assert_eq!(info.move_blockers, r.move_blockers);
            assert!(r.move_blockers.iter().any(|m| m.contains("接続先")));
            assert!(r.names.len() <= 3);
        }
        let entries = JournalPage {
            family: HistoryFamily::Metadata,
            after: None,
            limit: 1,
        }
        .read(tx, &s, 0)?;
        assert!(matches!(&entries[0].record,HistoryRecord::Metadata(m) if m.id==record.id));
        Ok(())
    })?;
    Ok(())
}

#[test]
fn trash_verification_belongs_to_the_session_and_scope() -> Test {
    let data = synthetic::generate(246, 200);
    let c = CatalogFixture::new()
        .snapshot(data.snapshots[1].clone())
        .build()?;
    let s = session();
    let trash = &data.pending_trash[0];
    let item = suwop_core::trash::TrashItem {
        identity: trash.assets[0].clone(),
        asset: data.snapshots[1].assets[2].clone(),
    };
    c.write(|tx| {
        let scope = tx.scope(Provider::Immich, &trash.scope)?;
        tx.put_trash(scope, "one", 3, &item)?;
        tx.put_trash(scope, "two", 7, &item)?;
        Ok(())
    })?;
    c.read(|tx| {
        assert_eq!(TrashSummary {}.read(tx, &s, 0)?.scopes[0].count, 2);
        let request = TrashPage {
            scope: GalleryDestinationKey {
                provider: Provider::Immich,
                scope: trash.scope.clone(),
            },
            after: Some(3),
            limit: 200,
        };
        let first = TrashPage {
            after: None,
            limit: 1,
            ..request.clone()
        }
        .window(tx, &s, 0)?;
        assert_eq!(first.next, Some(3));
        let last = TrashPage {
            after: first.next,
            limit: 1,
            ..request.clone()
        }
        .window(tx, &s, 0)?;
        assert!(last.next.is_none());
        assert_eq!(last.rows[0].ordinal, 7);
        let rows = request.read(tx, &s, 0)?;
        assert!(!rows[0].verified);
        let verified = SessionSnapshot {
            verified_trash: Some(trash.scope.clone()),
            ..session()
        };
        assert!(request.read(tx, &verified, 0)?[0].verified);
        assert_eq!(
            TrashSummary {}
                .read(tx, &verified, 0)?
                .verified
                .map(|k| k.scope),
            Some(trash.scope.clone())
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].ordinal, 7);
        Ok(())
    })?;
    Ok(())
}
#[test]
fn organization_pages_use_local_anniversaries_and_exact_physical_members() -> Test {
    let mut snapshot = synthetic::generate(246, 20).snapshots.remove(0);
    snapshot.assets.truncate(2);
    let mut a = snapshot.assets[0].clone();
    a.captured_at = Some(1_609_430_400.);
    a.latitude = Some(35.1);
    a.longitude = Some(139.5);
    snapshot.assets[0] = a.clone();
    a.key = snapshot.assets[1].key.clone();
    snapshot.assets[1] = a;
    let c = CatalogFixture::new().snapshot(snapshot).build()?;
    c.read(|tx| {
        let s = session();
        let places = OrganizationPlaces {
            after: None,
            limit: 100,
        }
        .read(tx, &s, 0)?;
        assert_eq!(places[0].latitude, Some(35.1));
        let RecordGroup::Place { cell } = places[0].group else {
            unreachable!()
        };
        assert!(
            OrganizationPlaces {
                after: Some(cell),
                limit: 1
            }
            .read(tx, &s, 0)?
            .is_empty()
        );
        let duplicates = OrganizationDuplicates {
            limit: 100,
            after: None,
        }
        .read(tx, &s, 0)?;
        let recollections = OrganizationRecollections {
            reference: suwop_core::organization::OrganizationDate {
                year: 2022,
                month: 1,
                day: 1,
                time_zone: "Asia/Tokyo".into(),
            },
        }
        .read(tx, &s, 0)?;
        // Both copies are one photo, which a place or a day shows once.
        for (groups, count) in [(places, 1), (duplicates, 2), (recollections, 1)] {
            assert_eq!(groups.len(), 1);
            assert_eq!(groups[0].count, count);
            assert!(groups[0].cover.is_some());
            let mut request = OrganizationRecords {
                group: groups[0].group.clone(),
                after: None,
                limit: 1,
            };
            let first = request.read(tx, &s, 0)?.remove(0);
            request.after = Some(first.ordinal);
            let second = request.read(tx, &s, 0)?.remove(0);
            assert_ne!(first.member.key, second.member.key);
            assert_eq!(second.preview.key, second.member.key);
        }
        assert!(
            OrganizationPlaces {
                after: None,
                limit: 100
            }
            .read(
                tx,
                &SessionSnapshot {
                    apple_ok: false,
                    ..session()
                },
                0
            )?
            .is_empty()
        );
        Ok(())
    })?;
    Ok(())
}
#[test]
fn page_limits_reject_zero_and_overflow() -> Test {
    let c = Catalog::open_temp()?;
    c.read(|tx| {
        let s = session();
        for limit in [0, 101] {
            assert!(Receipts { limit, after: None }.read(tx, &s, 0).is_err());
            assert!(
                JournalPage {
                    limit,
                    after: None,
                    family: HistoryFamily::Metadata
                }
                .read(tx, &s, 0)
                .is_err()
            );
            assert!(
                OrganizationPlaces { after: None, limit }
                    .read(tx, &s, 0)
                    .is_err()
            );
            assert!(
                OrganizationDuplicates { limit, after: None }
                    .read(tx, &s, 0)
                    .is_err()
            );
            assert!(
                OrganizationRecords {
                    limit,
                    after: None,
                    group: RecordGroup::Place { cell: 0 }
                }
                .read(tx, &s, 0)
                .is_err()
            );
        }
        for limit in [0, 201] {
            assert!(
                Albums {
                    key: None,
                    limit,
                    after: None,
                    sort: None,
                }
                .read(tx, &s, 0)
                .is_err()
            );
            assert!(
                TrashPage {
                    limit,
                    after: None,
                    scope: GalleryDestinationKey {
                        provider: Provider::Apple,
                        scope: "apple".into()
                    }
                }
                .read(tx, &s, 0)
                .is_err()
            );
        }
        for (before, after) in [(9, 0), (0, 9)] {
            assert!(
                ViewerPage {
                    before,
                    after,
                    spec: BrowserOptions::default(),
                    cursor: Cursor {
                        id: 1,
                        ordinal: None,
                        instant: None,
                        name: None
                    }
                }
                .read(tx, &s, 0)
                .is_err()
            );
        }
        Ok(())
    })?;
    Ok(())
}
#[test]
fn only_apple_members_seen_during_the_current_scan_are_revealed() -> Test {
    let mut assets = synthetic::gallery_batch(0, 2);
    assets[0].name = "first".into();
    assets[1].name = "second".into();
    assets[0].is_favorite = true;
    let c = Catalog::open_temp()?;
    c.write(|tx| {
        let scope = tx.scope(Provider::Apple, "apple")?;
        tx.upsert_assets(scope, &assets, Upsert::Verified)?;
        let scan = tx.begin_scan(scope)?;
        tx.scan_batch(scan, &assets[..1], &[])?;
        Ok(())
    })?;
    let s = SessionSnapshot::default();
    let spec = BrowserOptions {
        query: "first".into(),
        filter: PhotoFilter::Favorites,
        provider: Some(Provider::Apple),
        ..Default::default()
    };
    let rows = page(&c, &s, spec.clone())?;
    assert_eq!(rows.tiles.len(), 1);
    assert_eq!(rows.tiles[0].preview.key, assets[0].key);
    let layout = c.read(|tx| {
        GalleryLayout {
            spec,
            grouping: Grouping::All,
        }
        .read(tx, &s, 0)
    })?;
    assert_eq!((layout.counts.total, layout.counts.favorites), (1, 1));
    assert_eq!(page(&c, &s, BrowserOptions::default())?.tiles.len(), 1);
    Ok(())
}

#[test]
fn hierarchy_pages_omit_descendants_and_members_retain_each_physical_copy() -> Test {
    let mut snapshot = synthetic::generate(246, 20).snapshots.remove(0);
    snapshot.assets.truncate(2);
    let second = snapshot.assets[1].key.clone();
    snapshot.assets[1] = snapshot.assets[0].clone();
    snapshot.assets[1].key = second.clone();
    let first = snapshot.assets[0].key.clone();
    let catalog = CatalogFixture::new().snapshot(snapshot).build()?;
    let folder = AlbumKey {
        album_id: "folder".into(),
        ..album_key()
    };
    let nodes = serde_json::json!([
        {"key":folder,"title":"Folder","kind":"folder","parent":null,"children":[album_key()]},
        {"key":album_key(),"title":"One","kind":"album","parent":folder},
        {"key":AlbumKey{album_id:"b".into(),..album_key()},"title":"Two","kind":"album","parent":folder}
    ]);
    catalog.write(|tx| {
        let scope = tx.scope(Provider::Apple, "apple")?;
        tx.put_album_scope(scope, ScanAccess::Full, &nodes)?;
        let album = tx.put_album(scope, "a", 0, "One", &AlbumPermissions::default())?;
        tx.put_members(album, 3, &[first.asset_id.clone(), second.asset_id.clone()])
    })?;
    catalog.read(|tx| {
        let mut s = session();
        let mut level = CollectionPage {
            scope: GalleryDestinationKey {
                provider: Provider::Apple,
                scope: "apple".into(),
            },
            parent: None,
            after: None,
            limit: 1,
        };
        let root = level.read(tx, &s, 1)?;
        assert_eq!(root[0].collection.key, folder);
        assert_eq!(root[0].collection.children, []);
        level.parent = Some(folder.album_id);
        let one = level.read(tx, &s, 1)?;
        assert_eq!(one[0].collection.key, album_key());
        level.after = Some(one[0].ordinal);
        assert_eq!(level.read(tx, &s, 1)?[0].collection.title, "Two");
        let mut members = AlbumMembers {
            photo_id: None,
            key: album_key(),
            after: None,
            limit: 1,
        };
        let row = members.read(tx, &s, 1)?;
        assert_eq!(row[0].key, first);
        members.after = Some(row[0].ordinal);
        assert_eq!(members.read(tx, &s, 1)?[0].key, second);
        let anchor = ViewerAnchor {
            key: second,
            spec: album_spec(false),
            grouping: Grouping::All,
        };
        let found = anchor.read(tx, &s, 42)?;
        assert_eq!(found.cursor.map(|c| c.ordinal), Some(Some(3)));
        assert_eq!(found.position.map(|p| (p.seq, p.index)), Some((42, 0)));
        s.apple_ok = false;
        assert!(anchor.read(tx, &s, 43)?.cursor.is_none());
        assert!(members.read(tx, &s, 43)?.is_empty());
        assert!(level.read(tx, &s, 43)?.is_empty());
        Ok(())
    })?;
    Ok(())
}

#[test]
fn collection_navigation_bounds_siblings_and_excludes_nested_children() -> Test {
    let catalog = CatalogFixture::new().build()?;
    let nodes = (0..10000)
        .map(|i| {
            serde_json::json!({
                "key": AlbumKey { album_id: i.to_string(), ..album_key() }, "title":"group",
                "kind":"folder", "children":[album_key()]
            })
        })
        .collect::<Vec<_>>();
    catalog.write(|tx| {
        let scope = tx.scope(Provider::Apple, "apple")?;
        tx.put_album_scope(scope, ScanAccess::Full, &nodes)
    })?;
    catalog.read(|tx| {
        let mut request = CollectionPage {
            scope: GalleryDestinationKey {
                provider: Provider::Apple,
                scope: "apple".into(),
            },
            parent: None,
            after: None,
            limit: 101,
        };
        let rows = request.read(tx, &session(), 0)?;
        assert_eq!(rows.len(), 101);
        assert!(rows.iter().all(|r| r.collection.children.is_empty()));
        request.after = Some(rows[99].ordinal);
        let next = request.read(tx, &session(), 0)?;
        assert_eq!(next.len(), 101);
        assert_eq!(next[0].ordinal, rows[100].ordinal);
        request.limit = 201;
        assert!(request.read(tx, &session(), 0).is_err());
        Ok(())
    })?;
    Ok(())
}

#[test]
fn album_ordering_seeks_one_overlapping_page_of_physical_members() -> Test {
    let mut snapshot = synthetic::generate(246, 20).snapshots.remove(0);
    snapshot.assets = synthetic::gallery_batch(0, 700);
    let ids = snapshot
        .assets
        .iter()
        .map(|a| a.key.asset_id.clone())
        .collect::<Vec<_>>();
    let catalog = CatalogFixture::new().snapshot(snapshot).build()?;
    catalog.write(|tx| {
        let scope = tx.scope(Provider::Apple, "apple")?;
        tx.put_album_scope(scope, ScanAccess::Full, &serde_json::json!([]))?;
        let album = tx.put_album(scope, "a", 0, "album", &AlbumPermissions::default())?;
        tx.put_members(album, 0, &ids)
    })?;
    catalog.read(|tx| {
        let mut request = AlbumMembers {
            photo_id: None,
            key: album_key(),
            after: None,
            limit: 101,
        };
        let first = request.read(tx, &session(), 0)?;
        assert_eq!(first.len(), 101);
        let absent = AlbumKey {
            album_id: "missing".into(),
            ..album_key()
        };
        assert!(
            Albums {
                key: Some(absent),
                after: None,
                limit: 1,
                sort: None,
            }
            .read(tx, &session(), 0)?
            .is_empty()
        );
        let selected = AlbumMembers {
            key: album_key(),
            photo_id: tx.visible_id(&first[1].key, true)?,
            after: None,
            limit: 512,
        }
        .read(tx, &session(), 0)?;
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].key.asset_id, ids[1]);
        request.after = Some(first[98].ordinal);
        let next = request.read(tx, &session(), 0)?;
        assert_eq!(next.len(), 101);
        assert_eq!(next[0].key, first[99].key);
        assert_eq!(next[1].key, first[100].key);
        request.limit = 513;
        assert!(request.read(tx, &session(), 0).is_err());
        Ok(())
    })?;
    Ok(())
}

#[test]
fn selection_offers_bulk_actions_for_two_thousand_assets() -> Test {
    let mut fixture = CatalogFixture::new();
    for snapshot in synthetic::generate(246, 2000).snapshots {
        fixture = fixture.snapshot(snapshot);
    }
    let catalog = fixture.build()?;
    let s = session();
    catalog.write(|tx| tx.set_apple_gate(true))?;
    SelectionWrite::SelectAll {
        spec: BrowserOptions::default(),
        seq: catalog.seq().0,
    }
    .apply(&catalog, &s)?;
    let summary = catalog.read(|tx| SelectionSummary {}.read(tx, &s, 0))?;
    assert_eq!(summary.assets, 2000);
    assert!(matches!(
        summary.actions.as_slice(),
        [
            SelectionAction::Clear,
            SelectionAction::Share,
            SelectionAction::Transfer,
            SelectionAction::Favorite,
            SelectionAction::HideApple,
            SelectionAction::TrashApple,
            SelectionAction::TrashImmich
        ]
    ));
    assert!(serde_json::to_vec(&summary)?.len() < 256);
    Ok(())
}

#[test]
fn apple_trash_window_keeps_large_unknown_deletion_recoverable() -> Test {
    use suwop_core::trash::AppleTrashOperation;
    let data = synthetic::generate(246, 200);
    let c = CatalogFixture::new().build()?;
    let mut op = data.pending_apple_trash[0].clone();
    op.assets = (0..1500)
        .map(|i| {
            let mut a = op.assets[0].clone();
            a.key.asset_id = format!("trash-{i}");
            a
        })
        .collect();
    assert!(serde_json::to_vec(&op)?.len() > 256 * 1024);
    c.write(|tx| tx.fixture_journal(&op))?;
    c.read(|tx| {
        let page = JournalPage {
            family: HistoryFamily::AppleTrash,
            limit: 25,
            after: None,
        }
        .window(tx, &session(), 0)?;
        assert!(serde_json::to_vec(&page)?.len() < 2048);
        let HistoryRecord::AppleTrash(summary) = &page.rows[0].record else {
            return Err(StoreError::Invalid);
        };
        assert_eq!(summary.count, 1500);
        assert_eq!(summary.names, vec!["非公開の写真"; 3]);
        let stored = tx
            .journal::<AppleTrashOperation>(&summary.id)?
            .ok_or(StoreError::Invalid)?;
        assert_eq!(stored.value.assets, op.assets);
        Ok(())
    })?;
    Ok(())
}

#[test]
fn journal_bounds_work_even_when_the_whole_batch_is_invisible() -> Test {
    use suwop_core::metadata::MetadataOutcome;
    let data = synthetic::generate(246, 200);
    let c = CatalogFixture::new()
        .snapshot(data.snapshots[0].clone())
        .build()?;
    let mut row = data.metadata_operations[0].clone();
    row.outcome = MetadataOutcome::VerifiedApplied;
    c.write(|tx| {
        tx.grant_presentation(tx.read().asset_pk(&row.keys[0])?, true)?;
        for i in 0..130 {
            row.id = format!("history-{i}");
            row.before[0].values.description = if i == 0 {
                "x".repeat(100_000)
            } else {
                "ok".into()
            };
            let mut record = row.clone();
            if i != 0 {
                record.keys[0].asset_id = "absent".into();
            }
            tx.fixture_journal(&record)?;
        }
        Ok(())
    })?;
    c.read(|tx| {
        let mut q = JournalPage {
            family: HistoryFamily::Metadata,
            limit: 25,
            after: None,
        };
        let page = q.window(tx, &session(), 0)?;
        assert!(page.rows.is_empty());
        assert_eq!(page.next, Some(31));
        q.after = page.next;
        let last = q.window(tx, &session(), 0)?;
        assert_eq!(last.rows.len(), 1);
        assert_eq!(last.rows[0].ordinal, 1);
        assert!(last.next.is_none());
        Ok(())
    })?;
    Ok(())
}

#[test]
fn history_skips_invisible_rows_and_uses_the_original_across_pages() -> Test {
    use suwop_core::metadata::MetadataOutcome;
    let data = synthetic::generate(246, 200);
    let c = CatalogFixture::new()
        .snapshot(data.snapshots[0].clone())
        .build()?;
    let mut row = data.metadata_operations[0].clone();
    row.outcome = MetadataOutcome::VerifiedApplied;
    c.write(|tx| {
        tx.grant_presentation(tx.read().asset_pk(&row.keys[0])?, true)?;
        for i in 0..27 {
            row.id = format!("history-{i}");
            row.before[0].values.description = if i == 0 {
                "x".repeat(100_000)
            } else {
                "ok".into()
            };
            let mut record = row.clone();
            if i == 15 {
                record.keys[0].asset_id = "absent".into();
            }
            tx.fixture_journal(&record)?;
        }
        Ok(())
    })?;
    c.read(|tx| {
        let mut q = JournalPage {
            family: HistoryFamily::Metadata,
            limit: 25,
            after: None,
        };
        let page = q.window(tx, &session(), 0)?;
        assert_eq!(page.rows.len(), 25);
        let restore = page.rows[0].restore.as_ref().ok_or(StoreError::Invalid)?;
        assert!(restore.undo_reason.is_none());
        assert!(restore.original_reason.is_some());
        assert_eq!(page.next, Some(2));
        q.after = page.next;
        let last = q.window(tx, &session(), 0)?;
        assert_eq!(last.rows.len(), 1);
        assert_eq!(last.rows[0].ordinal, 1);
        assert!(last.next.is_none());
        Ok(())
    })?;
    Ok(())
}

#[test]
fn older_hide_uses_latest_visibility_even_on_another_page() -> Test {
    use suwop_core::apple_visibility::{
        VisibilityAction, VisibilityObservation, VisibilityOutcome,
    };
    let data = synthetic::generate(246, 200);
    let c = CatalogFixture::new().build()?;
    let mut hide = data.apple_visibility_operations[0].clone();
    hide.outcome = VisibilityOutcome::Applied;
    hide.targets[0].observation = Some(VisibilityObservation::ObservedHidden);
    assert!(
        hide.summary_with_history(std::slice::from_ref(&hide))
            .can_unhide
    );
    c.write(|tx| {
        tx.fixture_journal(&hide)?;
        let mut later = hide.clone();
        later.id = "later".into();
        later.action = VisibilityAction::Unhide;
        later.targets[0].observation = Some(VisibilityObservation::ObservedVisible);
        tx.fixture_journal(&later)
    })?;
    c.read(|tx| {
        let mut q = JournalPage {
            family: HistoryFamily::AppleVisibility,
            limit: 1,
            after: None,
        };
        q.after = q.window(tx, &session(), 0)?.next;
        let page = q.window(tx, &session(), 0)?;
        assert_eq!(page.rows[0].ordinal, 1);
        assert!(
            !page.rows[0]
                .visibility
                .as_ref()
                .ok_or(StoreError::Invalid)?
                .can_unhide
        );
        Ok(())
    })?;
    Ok(())
}

#[test]
fn apple_metadata_readback_preserves_competing_write_and_privacy_fences() -> Test {
    use suwop_repository::fences::FenceKind;
    let data = synthetic::generate(246, 200);
    let c = CatalogFixture::new()
        .snapshot(data.snapshots[0].clone())
        .build()?;
    let op = &data.metadata_operations[0];
    let key = &op.keys[0];
    let stage = c.persist_stage(op, None)?;
    let rev = stage.revision();
    stage.authorize(op)?;
    assert!(
        c.write(|tx| tx.begin_metadata_readback(&op.id, rev + 1, &op.keys))
            .is_err()
    );
    assert!(!c.read(|tx| tx.can_present(key, true))?);
    c.write(|tx| tx.begin_metadata_readback(&op.id, rev, &op.keys))?;
    c.read(|tx| {
        assert!(tx.can_present(key, true)?);
        assert!(!tx.can_operate(key, true)?);
        assert!(tx.metadata_held(key, Some("other"))?);
        assert!(!tx.metadata_held(key, Some(&op.id))?);
        let history = JournalPage {
            family: HistoryFamily::Metadata,
            limit: 10,
            after: None,
        };
        assert!(history.read(tx, &session(), 0)?.is_empty());
        Ok(())
    })?;
    c.write(|tx| tx.set_fences("private", FenceKind::AppProtected, &op.keys))?;
    assert!(!c.read(|tx| tx.can_present(key, true))?);
    c.write(|tx| tx.release_metadata_hold(&op.id, rev))?;
    assert!(!c.read(|tx| tx.can_present(key, true))?);
    Ok(())
}

fn library_with_ties_and_undated_photos() -> Result<std::sync::Arc<Catalog>, CommitError> {
    let mut data = synthetic::generate(246, 200);
    data.snapshots.truncate(2);
    for snapshot in &mut data.snapshots {
        for (asset, order) in snapshot.assets.iter_mut().zip(0_u32..) {
            asset.captured_at =
                (order % 7 != 0).then(|| 1_700_000_000. + f64::from(order / 3) * 40_000.);
        }
    }
    let members: Vec<_> = data.snapshots[0]
        .assets
        .iter()
        .step_by(5)
        .map(|asset| asset.key.asset_id.clone())
        .collect();
    let mut fixture = CatalogFixture::new();
    for snapshot in data.snapshots {
        fixture = fixture.snapshot(snapshot);
    }
    let catalog = fixture.build()?;
    catalog.write(|tx| {
        let scope = tx.scope(Provider::Apple, "apple")?;
        tx.put_album_scope(scope, ScanAccess::Full, &Vec::<String>::new())?;
        let add = AlbumPermissions {
            add: true,
            ..Default::default()
        };
        let album = tx.put_album(scope, "a", 0, "One", &add)?;
        tx.put_members(album, 0, &members)
    })?;
    Ok(catalog)
}

fn every_window() -> Vec<BrowserOptions> {
    let filters = [
        PhotoFilter::All,
        PhotoFilter::Favorites,
        PhotoFilter::Photos,
        PhotoFilter::Raw,
    ];
    let mut windows = vec![album_spec(true), album_spec(false)];
    for sort in [PhotoSort::Newest, PhotoSort::Oldest, PhotoSort::Name] {
        for filter in filters {
            for query in ["", "IMG", "2023年", "11月", "RAW", "immich", "One"] {
                windows.push(BrowserOptions {
                    sort,
                    filter,
                    query: query.into(),
                    ..Default::default()
                });
            }
        }
        windows.push(BrowserOptions {
            sort,
            query: "2023年".into(),
            ..album_spec(true)
        });
        windows.push(BrowserOptions {
            sort,
            presence: Some(Presence::AppleOnly),
            ..Default::default()
        });
    }
    windows
}

#[test]
fn a_window_opens_with_the_photos_that_a_walk_finds() -> Test {
    let catalog = library_with_ties_and_undated_photos()?;
    for apple_ok in [true, false] {
        let session = SessionSnapshot {
            apple_ok,
            ..session()
        };
        let mut found = 0;
        for spec in every_window() {
            let grouping = Grouping::All;
            let sections = DateSections {
                after: None,
                grouping,
                limit: 16,
                spec: spec.clone(),
            };
            catalog.snapshot(|tx, seq| {
                let start = |page: SectionPage| {
                    let first = page.sections.into_iter().next();
                    first.map(|section| (section.count, section.start.id, section.start.ordinal))
                };
                let walked = start(sections.read(tx, &session, seq.0)?);
                let opened = start(sections.opening(tx, &session, seq.0)?);
                let layout = GalleryLayout {
                    grouping,
                    spec: spec.clone(),
                }
                .read(tx, &session, seq.0)?;
                assert_eq!(opened, walked, "{spec:?}");
                assert_eq!(
                    layout.total,
                    walked.map_or(0, |(count, ..)| count),
                    "{spec:?}"
                );
                assert_eq!(layout.sections, u32::from(walked.is_some()), "{spec:?}");
                found += usize::from(walked.is_some());
                Ok(())
            })?;
        }
        assert!(found > 40, "{apple_ok} {found}");
    }
    Ok(())
}

#[test]
fn the_viewer_finds_the_place_of_every_photo() -> Test {
    let catalog = library_with_ties_and_undated_photos()?;
    for sort in [PhotoSort::Newest, PhotoSort::Oldest, PhotoSort::Name] {
        let spec = BrowserOptions {
            sort,
            ..Default::default()
        };
        let tiles = page(&catalog, &session(), spec.clone())?.tiles;
        assert!(tiles.iter().any(|tile| tile.cursor.instant.is_none()));
        for (tile, index) in tiles.into_iter().zip(0..) {
            let anchor = ViewerAnchor {
                key: tile.preview.key,
                spec: spec.clone(),
                grouping: Grouping::All,
            };
            let found = catalog.snapshot(|tx, seq| anchor.read(tx, &session(), seq.0))?;
            let place = found
                .position
                .map(|position| (position.section, position.index));
            assert_eq!(place, Some((None, index)), "{sort:?}");
            let cursor = found.cursor.ok_or("no cursor")?;
            assert_eq!(cursor.id, tile.id);
            assert_eq!(cursor.instant, tile.cursor.instant);
        }
    }
    Ok(())
}
