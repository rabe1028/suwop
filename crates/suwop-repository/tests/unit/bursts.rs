use super::BurstPhoto;
use crate::{
    Catalog,
    fences::{Fence, FenceKind},
    fixture::CatalogFixture,
    metadata::{AssetMetadata, AssetMetadataEntry},
    model::{AppleVisibility, LibrarySnapshot, Provider, ScanAccess, StoredAsset},
    tests::{asset, put},
};
use std::sync::Arc;

type Test = std::result::Result<(), Box<dyn std::error::Error>>;

fn taken(id: usize, at: f64) -> StoredAsset {
    StoredAsset {
        captured_at: Some(at),
        ..asset(Provider::Apple, id)
    }
}

fn of(asset: &StoredAsset, burst: Option<&str>, represents: bool) -> AssetMetadataEntry {
    AssetMetadataEntry {
        key: asset.key.clone(),
        metadata: AssetMetadata {
            burst_id: burst.map(Into::into),
            represents_burst: Some(represents),
            caption: Some("burst".into()),
            ..AssetMetadata::default()
        },
    }
}

fn library(
    assets: &[StoredAsset],
) -> std::result::Result<Arc<Catalog>, Box<dyn std::error::Error>> {
    Ok(CatalogFixture::new()
        .snapshot(LibrarySnapshot {
            provider: Provider::Apple,
            scope: "Apple".into(),
            access: ScanAccess::Full,
            scanned_at: Some(1.),
            assets: assets.to_vec(),
        })
        .build()?)
}

fn burst(
    catalog: &Catalog,
    of: &StoredAsset,
) -> std::result::Result<Vec<(String, bool)>, Box<dyn std::error::Error>> {
    Ok(catalog.read(|tx| {
        let id = tx.db.query_row(
            "SELECT photo_id FROM asset WHERE native_id=?",
            [&of.key.asset_id],
            |row| row.get(0),
        )?;
        tx.burst(id)?
            .into_iter()
            .map(|BurstPhoto { id, represents }| {
                let name = tx.db.query_row(
                    "SELECT native_id FROM asset WHERE photo_id=?",
                    [id],
                    |row| row.get(0),
                )?;
                Ok((name, represents))
            })
            .collect()
    })?)
}

#[test]
fn a_burst_lists_its_photos_in_the_order_they_were_taken() -> Test {
    let photos = [
        taken(1, 30.),
        taken(2, 10.),
        taken(3, 20.),
        taken(4, 15.),
        taken(5, 16.),
    ];
    let catalog = library(&photos)?;
    catalog.write(|tx| {
        tx.put_metadata(&[
            of(&photos[0], Some("a\"é"), false),
            of(&photos[1], Some("a\"é"), false),
            of(&photos[2], Some("a\"é"), true),
            of(&photos[3], Some("b"), true),
            of(&photos[4], None, false),
        ])
    })?;
    let expected = [("2", false), ("3", true), ("1", false)].map(|(id, r)| (id.to_owned(), r));
    for photo in &photos[..3] {
        assert_eq!(burst(&catalog, photo)?, expected);
    }
    assert_eq!(burst(&catalog, &photos[3])?, [("4".to_owned(), true)]);
    assert_eq!(burst(&catalog, &photos[4])?, []);
    Ok(())
}

#[test]
fn a_hidden_photo_is_missing_from_its_burst() -> Test {
    let photos = [taken(1, 1.), taken(2, 2.), taken(3, 3.)];
    let catalog = library(&photos)?;
    let all = photos.each_ref().map(|photo| of(photo, Some("a"), false));
    catalog.write(|tx| tx.put_metadata(&all))?;
    let mut hidden = photos[1].clone();
    hidden.apple_visibility = AppleVisibility::Hidden;
    catalog.write(|tx| put(tx, &hidden))?;
    let shown = burst(&catalog, &photos[0])?;
    assert_eq!(shown, [("1".to_owned(), false), ("3".to_owned(), false)]);
    Ok(())
}

#[test]
fn a_protected_photo_is_missing_from_its_burst() -> Test {
    let photos = [taken(1, 1.), taken(2, 2.), taken(3, 3.)];
    let catalog = library(&photos)?;
    let all = photos.each_ref().map(|photo| of(photo, Some("a"), false));
    catalog.write(|tx| tx.put_metadata(&all))?;
    assert_eq!(burst(&catalog, &photos[0])?.len(), 3);
    let fence = Fence::new(FenceKind::AppProtected, &photos[1].key);
    catalog.write(|tx| tx.replace_fences("test", &[fence]))?;
    let shown = burst(&catalog, &photos[0])?;
    assert_eq!(shown, [("1".to_owned(), false), ("3".to_owned(), false)]);
    Ok(())
}
