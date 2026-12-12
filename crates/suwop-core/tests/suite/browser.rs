use super::common;
use std::collections::BTreeMap;
use suwop_core::{
    browser::{
        BrowserOptions, BrowserView, PhotoFilter, PhotoSort, browse_with_descriptions, photo_id,
    },
    domain::{AssetKey, Presence, Provider, ResourceRole, StoredAsset, UnifiedPhoto},
};

fn date(photo: &UnifiedPhoto) -> Option<f64> {
    photo
        .assets
        .iter()
        .filter_map(|a| a.captured_at)
        .filter(|d| d.is_finite())
        .max_by(f64::total_cmp)
}

pub(super) fn browse(photos: &[UnifiedPhoto], options: &BrowserOptions) -> BrowserView {
    let dates = photos.iter().map(|p| (photo_id(p), date(p))).collect();
    browse_with_dates(photos, options, &dates)
}
fn browse_with_dates(
    photos: &[UnifiedPhoto],
    options: &BrowserOptions,
    dates: &BTreeMap<String, Option<f64>>,
) -> BrowserView {
    browse_with_descriptions(photos, options, dates, &BTreeMap::new())
}

fn photo(id: &str, date: Option<f64>, role: ResourceRole, favorite: bool) -> UnifiedPhoto {
    UnifiedPhoto {
        presence: Presence::AppleOnly,
        assets: vec![StoredAsset {
            name: format!("{id}.JPG"),
            captured_at: date,
            resources: vec![suwop_core::domain::PhotoResource {
                id: "original".into(),
                name: format!("{id}.JPG"),
                role,
                sha1: None,
                bytes: None,
            }],
            is_favorite: favorite,
            ..common::stored_asset(AssetKey {
                provider: Provider::Apple,
                scope: "library".into(),
                asset_id: id.into(),
            })
        }],
    }
}
#[test]
fn sort_keeps_unknown_dates_last_and_is_stable() {
    let photos = vec![
        photo("unknown", None, ResourceRole::Image, false),
        photo("late", Some(20.0), ResourceRole::Image, false),
        photo("early", Some(10.0), ResourceRole::Image, false),
    ];
    let mut options = BrowserOptions::default();
    assert_eq!(
        browse(&photos, &options).photo_ids,
        vec![
            photo_id(&photos[1]),
            photo_id(&photos[2]),
            photo_id(&photos[0])
        ]
    );
    options.sort = PhotoSort::Oldest;
    assert_eq!(
        browse(&photos, &options).photo_ids,
        vec![
            photo_id(&photos[2]),
            photo_id(&photos[1]),
            photo_id(&photos[0])
        ]
    );
    options.sort = PhotoSort::Name;
    assert_eq!(
        browse(&photos, &options).photo_ids,
        vec![
            photo_id(&photos[2]),
            photo_id(&photos[1]),
            photo_id(&photos[0])
        ]
    );
}

#[test]
fn subsecond_dates_before_the_unix_epoch_search_the_correct_calendar_day() {
    let photos = vec![
        photo("before", Some(-0.25), ResourceRole::Image, false),
        photo("after", Some(0.25), ResourceRole::Image, false),
    ];
    for (query, index) in [("1969-12-31", 0), ("1970-01-01", 1)] {
        let view = browse(
            &photos,
            &BrowserOptions {
                query: query.into(),
                time_zone: Some("UTC".into()),
                ..BrowserOptions::default()
            },
        );
        assert_eq!(view.photo_ids, vec![photo_id(&photos[index])]);
    }
}
#[test]
fn search_and_filters_combine_without_changing_collection_counts() {
    let mut photos = vec![
        photo("Summer", Some(1_704_067_200.0), ResourceRole::Image, true),
        photo("Winter", Some(10.0), ResourceRole::Video, false),
    ];
    photos[0].presence = Presence::Both;
    let mut options = BrowserOptions {
        query: "SUMMER 2024".into(),
        filter: PhotoFilter::Favorites,
        presence: Some(Presence::Both),
        ..BrowserOptions::default()
    };
    let view = browse(&photos, &options);
    assert_eq!(view.photo_ids, vec![photo_id(&photos[0])]);
    assert_eq!(view.total, 2);
    assert_eq!(view.favorites, 1);
    assert_eq!(view.videos, 1);
    options.presence = Some(Presence::ImmichOnly);
    assert_eq!(browse(&photos, &options).photo_ids, [] as [String; 0]);
    options.presence = None;
    options.query = "summer absent".into();
    assert_eq!(browse(&photos, &options).photo_ids, [] as [String; 0]);
}
#[test]
fn media_collections_distinguish_live_companions_from_regular_videos() {
    let photos = vec![
        photo("raw", None, ResourceRole::RawImage, false),
        photo("live", None, ResourceRole::LiveVideo, false),
        photo("video", None, ResourceRole::Video, false),
    ];
    for (filter, indices) in [
        (PhotoFilter::Raw, vec![0]),
        (PhotoFilter::Live, vec![1]),
        (PhotoFilter::Videos, vec![2]),
        (PhotoFilter::Photos, vec![1, 0]),
    ] {
        let view = browse(
            &photos,
            &BrowserOptions {
                filter,
                ..BrowserOptions::default()
            },
        );
        assert_eq!(
            view.photo_ids,
            indices
                .into_iter()
                .map(|i| photo_id(&photos[i]))
                .collect::<Vec<_>>()
        );
    }
}
#[test]
fn merged_favorites_count_once_and_ids_match_the_swift_bridge() {
    let mut item = photo("a", None, ResourceRole::Image, false);
    let mut other = item.assets[0].clone();
    other.key.provider = Provider::Immich;
    other.key.asset_id = "b".into();
    other.is_favorite = true;
    item.assets.push(other);
    assert_eq!(photo_id(&item), "apple|library|a+immich|library|b");
    let view = browse(
        &[item],
        &BrowserOptions {
            filter: PhotoFilter::Favorites,
            ..BrowserOptions::default()
        },
    );
    assert_eq!(view.favorites, 1);
    assert_eq!(view.photo_ids.len(), 1);
}
#[test]
fn browsing_remains_available_while_native_work_is_running() {
    use crux_core::Core;
    use suwop_core::app::{CatalogFixture, Event, TestApp, TestLibrary};
    use suwop_core::domain::{LibrarySnapshot, ScanAccess};
    let item = photo("a", None, ResourceRole::Image, true);
    let id = photo_id(&item);
    let core = Core::new_with(
        TestApp,
        TestLibrary {
            state: CatalogFixture {
                schema_version: suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION,
                apple_scope: "library".into(),
                snapshots: vec![LibrarySnapshot {
                    provider: Provider::Apple,
                    scope: "library".into(),
                    assets: item.assets,
                    access: ScanAccess::Full,
                    scanned_at: None,
                }],
                ..CatalogFixture::default()
            },
            model: suwop_core::app::Model {
                busy: true,
                ..suwop_core::app::Model::default()
            },
        },
    );
    assert!(
        core.process_event(Event::Browse {
            options: BrowserOptions {
                filter: PhotoFilter::Favorites,
                ..BrowserOptions::default()
            }
        })
        .is_empty()
    );
    assert!(core.view().busy);
    assert_eq!(core.view().browser.photo_ids, vec![id]);
}

#[test]
fn provider_filter_selects_projected_members_without_changing_verified_presence()
-> Result<(), serde_json::Error> {
    use crux_core::Core;
    use serde_json::json;
    use suwop_core::app::{CatalogFixture, Event, TestApp, TestLibrary};
    use suwop_core::domain::{AppleVisibility, LibrarySnapshot, ScanAccess};

    let make_asset = |id, provider, captured_at, fingerprint: Option<&str>| {
        let mut asset = photo(id, captured_at, ResourceRole::Image, false)
            .assets
            .remove(0);
        asset.key.provider = provider;
        asset.resources[0].sha1 = fingerprint.map(str::to_owned);
        asset
    };
    let shared_hash = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let verified_hash = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let unrelated_hash = "cccccccccccccccccccccccccccccccccccccccc";
    let apple_assets = vec![
        make_asset("pending", Provider::Apple, Some(30.0), None),
        make_asset("shared-a", Provider::Apple, Some(20.0), Some(shared_hash)),
        make_asset(
            "verified-a",
            Provider::Apple,
            Some(10.0),
            Some(verified_hash),
        ),
        StoredAsset {
            apple_visibility: AppleVisibility::Hidden,
            ..make_asset("hidden", Provider::Apple, Some(40.0), None)
        },
    ];
    let immich_assets = vec![
        make_asset("shared-i", Provider::Immich, Some(20.0), Some(shared_hash)),
        make_asset(
            "unrelated",
            Provider::Immich,
            Some(5.0),
            Some(unrelated_hash),
        ),
    ];
    let core = Core::new_with(
        TestApp,
        TestLibrary {
            state: CatalogFixture {
                schema_version: suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION,
                apple_scope: "library".into(),
                snapshots: [
                    (Provider::Apple, apple_assets),
                    (Provider::Immich, immich_assets),
                ]
                .into_iter()
                .map(|(provider, assets)| LibrarySnapshot {
                    provider,
                    scope: "library".into(),
                    assets,
                    access: ScanAccess::Full,
                    scanned_at: Some(50.0),
                })
                .collect(),
                ..CatalogFixture::default()
            },
            model: suwop_core::app::Model {
                ..suwop_core::app::Model::default()
            },
        },
    );
    let pending = "apple|library|pending";
    let shared = "apple|library|shared-a+immich|library|shared-i";
    let verified = "apple|library|verified-a";
    let unrelated = "immich|library|unrelated";
    let browse_options = |options| {
        assert!(core.process_event(Event::Browse { options }).is_empty());
        core.view().browser.photo_ids
    };
    for (provider, expected) in [
        (Provider::Apple, vec![pending, shared, verified]),
        (Provider::Immich, vec![shared, unrelated]),
    ] {
        let options = BrowserOptions {
            provider: Some(provider),
            ..BrowserOptions::default()
        };
        assert_eq!(browse_options(options), expected);
    }

    let legacy_options = serde_json::from_value(json!({
        "query": "",
        "filter": "all",
        "sort": "newest",
        "presence": "appleOnly"
    }))?;
    assert_eq!(browse_options(legacy_options), vec![verified]);
    let public = core.view();
    let presence = |id| {
        public
            .photos
            .iter()
            .find(|p| photo_id(p) == id)
            .map(|p| p.presence)
    };
    assert_eq!(presence(pending), Some(Presence::Unverified));
    assert_eq!(presence(shared), Some(Presence::Both));
    Ok(())
}

fn destinations_of(
    snapshots: Vec<suwop_core::domain::LibrarySnapshot>,
) -> Vec<(Provider, String, Option<String>)> {
    use crux_core::Core;
    use suwop_core::app::{CatalogFixture, TestApp, TestLibrary};
    let core = Core::new_with(
        TestApp,
        TestLibrary {
            state: CatalogFixture {
                schema_version: suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION,
                apple_scope: "library".into(),
                snapshots,
                ..CatalogFixture::default()
            },
            model: suwop_core::app::Model {
                ..suwop_core::app::Model::default()
            },
        },
    );
    core.view()
        .gallery_destinations
        .into_iter()
        .map(|d| (d.key.provider, d.key.scope, d.host))
        .collect()
}
fn snapshot_of(
    provider: Provider,
    scope: &str,
    access: suwop_core::domain::ScanAccess,
    ids: &[&str],
) -> suwop_core::domain::LibrarySnapshot {
    suwop_core::domain::LibrarySnapshot {
        provider,
        scope: scope.into(),
        assets: ids
            .iter()
            .map(|id| {
                common::stored_asset(AssetKey {
                    provider,
                    scope: scope.into(),
                    asset_id: (*id).into(),
                })
            })
            .collect(),
        access,
        scanned_at: Some(1.0),
    }
}
const USER: &str = "11111111-2222-3333-4444-555555555555";

#[test]
fn destinations_are_sorted_unique_and_apple_is_limited_to_the_current_scope() {
    use suwop_core::domain::ScanAccess::Full;
    let immich_b = format!("https://b.example:2283#{USER}");
    let immich_a = format!("https://a.example#{USER}");
    let listed = destinations_of(vec![
        snapshot_of(Provider::Immich, &immich_b, Full, &["x"]),
        snapshot_of(Provider::Apple, "stale-library", Full, &["old"]),
        snapshot_of(Provider::Apple, "library", Full, &["a"]),
        snapshot_of(Provider::Immich, &immich_a, Full, &["y"]),
        snapshot_of(Provider::Immich, &immich_a, Full, &["z"]),
    ]);
    assert_eq!(
        listed,
        vec![
            (Provider::Apple, "library".into(), None),
            (Provider::Immich, immich_a, Some("a.example".into())),
            (Provider::Immich, immich_b, Some("b.example:2283".into())),
        ]
    );
}

#[test]
fn unavailable_destinations_remain_only_while_they_contribute_gallery_members() {
    use suwop_core::domain::ScanAccess::{Full, Unavailable};
    let kept = format!("https://kept.example#{USER}");
    let dropped = format!("https://dropped.example#{USER}");
    let listed = destinations_of(vec![
        snapshot_of(Provider::Apple, "library", Full, &["a"]),
        snapshot_of(Provider::Immich, &kept, Unavailable, &["cached"]),
        snapshot_of(Provider::Immich, &dropped, Unavailable, &[]),
        snapshot_of(Provider::Amazon, "amazon", Unavailable, &[]),
    ]);
    assert_eq!(
        listed.iter().map(|d| d.1.as_str()).collect::<Vec<_>>(),
        vec!["library", kept.as_str()]
    );
}

#[test]
fn malformed_immich_scopes_have_no_host() {
    use suwop_core::domain::ScanAccess::Full;
    let listed = destinations_of(vec![snapshot_of(
        Provider::Immich,
        "not-a-scope",
        Full,
        &["a"],
    )]);
    assert_eq!(listed, vec![(Provider::Immich, "not-a-scope".into(), None)]);
}

#[test]
fn original_match_filter_groups_presence_values() {
    use suwop_core::browser::OriginalMatchFilter::{MatchingCopies, NeedsReview, NoMatch};
    let presences = [
        Presence::Both,
        Presence::Multiple,
        Presence::AppleOnly,
        Presence::ImmichOnly,
        Presence::Amazon,
        Presence::Partial,
        Presence::Unverified,
    ];
    let photos: Vec<_> = presences
        .iter()
        .enumerate()
        .map(|(i, presence)| {
            let mut item = photo(
                &format!("p{i}"),
                Some(100.0 - f64::from(u8::try_from(i).unwrap_or_default())),
                ResourceRole::Image,
                false,
            );
            item.presence = *presence;
            item
        })
        .collect();
    for (filter, indices) in [
        (MatchingCopies, vec![0, 1]),
        (NoMatch, vec![2, 3]),
        (NeedsReview, vec![4, 5, 6]),
    ] {
        let view = browse(
            &photos,
            &BrowserOptions {
                original_match: Some(filter),
                ..BrowserOptions::default()
            },
        );
        assert_eq!(
            view.photo_ids,
            indices
                .into_iter()
                .map(|i| photo_id(&photos[i]))
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn destination_filter_matches_exact_provider_and_scope() {
    use suwop_core::browser::GalleryDestinationKey;
    let mut shared = photo("shared", Some(3.0), ResourceRole::Image, false);
    let mut copy = shared.assets[0].clone();
    copy.key.provider = Provider::Immich;
    copy.key.scope = "server-a".into();
    shared.assets.push(copy);
    let mut other = photo("other", Some(2.0), ResourceRole::Image, false);
    other.assets[0].key.provider = Provider::Immich;
    other.assets[0].key.scope = "server-b".into();
    let apple_only = photo("local", Some(1.0), ResourceRole::Image, false);
    let photos = vec![shared, other, apple_only];
    let select = |provider, scope: &str| {
        browse(
            &photos,
            &BrowserOptions {
                destination: Some(GalleryDestinationKey {
                    provider,
                    scope: scope.into(),
                }),
                ..BrowserOptions::default()
            },
        )
        .photo_ids
    };
    assert_eq!(
        select(Provider::Immich, "server-a"),
        vec![photo_id(&photos[0])]
    );
    assert_eq!(
        select(Provider::Immich, "server-b"),
        vec![photo_id(&photos[1])]
    );
    assert_eq!(
        select(Provider::Apple, "library"),
        vec![photo_id(&photos[0]), photo_id(&photos[2])]
    );
    assert_eq!(select(Provider::Immich, "server-c"), [] as [String; 0]);
}
