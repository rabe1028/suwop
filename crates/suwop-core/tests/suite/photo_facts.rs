use super::queries::{page, session};
use suwop_core::{
    browser::BrowserOptions,
    domain::{AppleFacts, LibrarySnapshot, Provider, ScanAccess, describe_apple_page},
    metadata::{AssetMetadata, AssetMetadataEntry, MediaKind},
    query::*,
    synthetic,
};
use suwop_repository::fixture::CatalogFixture;

type Test = Result<(), Box<dyn std::error::Error>>;

fn catalog(count: usize) -> Result<std::sync::Arc<Catalog>, Box<dyn std::error::Error>> {
    Ok(CatalogFixture::new()
        .snapshot(LibrarySnapshot {
            provider: Provider::Apple,
            scope: "apple".into(),
            assets: synthetic::gallery_batch(0, count),
            access: ScanAccess::Full,
            scanned_at: Some(1_700_000_000.),
        })
        .build()?)
}

#[test]
fn a_caption_can_be_searched_unless_only_apple_may_show_it() -> Test {
    let catalog = catalog(2)?;
    let entry = AssetMetadataEntry {
        key: synthetic::gallery_batch(0, 1).remove(0).key,
        metadata: AssetMetadata {
            caption: Some("夏のキャンプ".into()),
            ..Default::default()
        },
    };
    catalog.write(|tx| tx.put_metadata(&[entry]))?;
    let search = BrowserOptions {
        query: "キャンプ".into(),
        ..Default::default()
    };
    assert_eq!(page(&catalog, &session(), search.clone())?.tiles.len(), 1);
    let closed = suwop_core::session::SessionSnapshot {
        apple_ok: false,
        ..session()
    };
    assert_eq!(page(&catalog, &closed, search)?.tiles.len(), 0);
    Ok(())
}

#[test]
fn a_burst_is_known_from_two_photos_on_and_only_while_apple_may_show_it() -> Test {
    let catalog = catalog(4)?;
    let burst = |id, s: &suwop_core::session::SessionSnapshot| {
        catalog.read(|tx| BurstLookup { id }.read(tx, s, 7))
    };
    let of = |index: usize, burst: &str, represents| AssetMetadataEntry {
        key: synthetic::gallery_batch(index, 1).remove(0).key,
        metadata: AssetMetadata {
            burst_id: Some(burst.into()),
            represents_burst: Some(represents),
            ..Default::default()
        },
    };
    let entries = [of(0, "a", false), of(1, "a", true), of(2, "b", true)];
    catalog.write(|tx| tx.put_metadata(&entries))?;
    let known = burst(1, &session())?;
    assert_eq!((known.seq, known.photos.len()), (7, 2));
    assert!(known.photos.contains(&1));
    assert!(known.representative.is_some_and(|id| id != 1));
    let none = BurstReply {
        seq: 7,
        photos: vec![],
        representative: None,
    };
    for id in [3, 4, 99] {
        assert_eq!(burst(id, &session())?, none, "{id}");
    }
    let closed = suwop_core::session::SessionSnapshot {
        apple_ok: false,
        ..session()
    };
    assert_eq!(burst(1, &closed)?, none);
    Ok(())
}

#[test]
fn a_page_keeps_what_apple_says_within_its_limits() {
    let facts = |metadata| AppleFacts {
        asset: synthetic::gallery_batch(0, 1).remove(0),
        full_access: true,
        can_delete: true,
        burst: false,
        shared: false,
        live: false,
        metadata,
    };
    let long = AssetMetadata {
        caption: Some("海".repeat(10_000)),
        kinds: vec![MediaKind::Panoramas],
        ..Default::default()
    };
    let page = describe_apple_page(vec![facts(Some(long)), facts(None)]);
    let kept = page[0].metadata.clone().unwrap_or_default();
    assert_eq!(kept.caption_truncated, Some(true));
    assert_eq!(kept.kinds, [MediaKind::Panoramas]);
    assert!(kept.caption.is_some_and(|caption| caption.len() <= 2048));
    assert!(page[1].metadata.is_none());
}
