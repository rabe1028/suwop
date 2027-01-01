use crate::{
    fences::{Fence, FenceKind},
    fixture::CatalogFixture,
    insight::*,
    metadata::AssetPerson,
    model::*,
    tests::{asset, put, snapshot},
    *,
};
use std::sync::Arc;

type Test = std::result::Result<(), Box<dyn std::error::Error>>;

fn photo(number: usize) -> StoredAsset {
    asset(Provider::Immich, number)
}

fn library(photos: &[StoredAsset]) -> std::result::Result<Arc<Catalog>, CommitError> {
    let mut all = snapshot(photos[0].clone());
    all.assets = photos.to_vec();
    CatalogFixture::new().snapshot(all).build()
}

fn offered(catalog: &Catalog, kind: InsightKind, version: u32) -> Result<Vec<String>> {
    catalog.read(|tx| {
        let (mut names, mut after) = (vec![], None);
        loop {
            let page = tx.pending_insights(kind, version, after, 2)?;
            assert!(page.assets.len() <= 2);
            names.extend(page.assets.into_iter().map(|asset| asset.key.asset_id));
            let Some(next) = page.next else {
                return Ok(names);
            };
            after = Some(next);
        }
    })
}

fn result(asset: &StoredAsset, outcome: InsightOutcome) -> InsightResult {
    InsightResult {
        key: asset.key.clone(),
        revision: asset.revision.clone(),
        outcome,
    }
}

fn read(asset: &StoredAsset, text: &str) -> InsightResult {
    result(asset, InsightOutcome::Text { text: text.into() })
}

fn submit(
    catalog: &Catalog,
    results: Vec<InsightResult>,
) -> std::result::Result<(u32, u32), CommitError> {
    let receipt = catalog.write(|tx| tx.submit_insights(1, results))?.value;
    Ok((receipt.saved, receipt.stale))
}

fn progress(catalog: &Catalog, kind: InsightKind, version: u32) -> Result<(u32, u32, u32)> {
    let told = catalog.read(|tx| tx.insight_progress(kind, version))?;
    Ok((told.pending, told.done, told.failed))
}

fn searched(catalog: &Catalog) -> Result<String> {
    catalog.read(|tx| {
        assert!(tx.matches_rebuild()?);
        Ok(tx.db.query_row(
            "SELECT coalesce(group_concat(text||coalesce(contents,'')),'') FROM photo_text",
            [],
            |row| row.get(0),
        )?)
    })
}

#[test]
fn every_photo_is_offered_until_this_version_has_looked_at_it() -> Test {
    let photos = (0..5).map(photo).collect::<Vec<_>>();
    let catalog = library(&photos)?;
    let all = ["0", "1", "2", "3", "4"];
    assert_eq!(offered(&catalog, InsightKind::Text, 1)?, all);
    let failed = InsightOutcome::Failed {
        kind: InsightKind::Text,
        reason: "読めない画像".into(),
    };
    let results = vec![read(&photos[1], "合計 980円"), result(&photos[3], failed)];
    assert_eq!(submit(&catalog, results)?, (2, 0));
    assert_eq!(offered(&catalog, InsightKind::Text, 1)?, ["0", "2", "4"]);
    assert_eq!(progress(&catalog, InsightKind::Text, 1)?, (3, 1, 1));
    let text = searched(&catalog)?;
    assert!(text.contains("合計 980円") && !text.contains("読めない画像"));
    assert_eq!(progress(&catalog, InsightKind::Scene, 1)?, (5, 0, 0));
    assert_eq!(progress(&catalog, InsightKind::Text, 2)?, (5, 0, 0));
    assert_eq!(offered(&catalog, InsightKind::Text, 2)?, all);

    let again = catalog.write(|tx| tx.retry_failed_insights(InsightKind::Text))?;
    assert_eq!(again.value, 1);
    assert_eq!(
        offered(&catalog, InsightKind::Text, 1)?,
        ["0", "2", "3", "4"]
    );
    assert_eq!(progress(&catalog, InsightKind::Text, 1)?, (4, 1, 0));
    Ok(())
}

#[test]
fn a_finding_ends_with_the_revision_it_was_made_for() -> Test {
    let old = photo(1);
    let catalog = library(std::slice::from_ref(&old))?;
    submit(&catalog, vec![read(&old, "旧い文字")])?;
    assert!(searched(&catalog)?.contains("旧い文字"));
    let mut new = old.clone();
    new.revision = "changed".into();
    catalog.write(|tx| put(tx, &new))?;
    assert_eq!(progress(&catalog, InsightKind::Text, 1)?, (1, 0, 0));
    assert_eq!(submit(&catalog, vec![read(&old, "旧い文字")])?, (0, 1));
    assert!(!searched(&catalog)?.contains("旧い文字"));
    assert_eq!(submit(&catalog, vec![read(&new, "新しい文字")])?, (1, 0));
    assert!(searched(&catalog)?.contains("新しい文字"));
    Ok(())
}

/// The revisions that both providers make include the coordinates.
#[test]
fn a_photo_that_was_moved_on_the_map_loses_its_place_until_it_is_looked_up_again() -> Test {
    let at = |latitude: f64, longitude: f64| {
        let mut asset = photo(1);
        (asset.latitude, asset.longitude) = (Some(latitude), Some(longitude));
        asset.revision = format!("{latitude}|{longitude}");
        asset
    };
    let place = |city: &str| InsightOutcome::Place {
        place: PlaceName {
            city: Some(city.into()),
            ..Default::default()
        },
    };
    let (old, new) = (at(35., 139.), at(43., 141.));
    let catalog = library(std::slice::from_ref(&old))?;
    submit(&catalog, vec![result(&old, place("鎌倉市"))])?;
    assert!(searched(&catalog)?.contains("鎌倉市"));
    assert_eq!(progress(&catalog, InsightKind::Place, 1)?, (0, 1, 0));
    catalog.write(|tx| put(tx, &new))?;
    assert_eq!(progress(&catalog, InsightKind::Place, 1)?, (1, 0, 0));
    assert_eq!(offered(&catalog, InsightKind::Place, 1)?, ["1"]);
    assert!(!searched(&catalog)?.contains("鎌倉市"));
    let shown = catalog.read(|tx| facts::Facts::load(tx.db, 1))?;
    assert_eq!(facts::CopyFacts::from(shown).place, None);
    assert_eq!(
        submit(&catalog, vec![result(&old, place("鎌倉市"))])?,
        (0, 1)
    );
    submit(&catalog, vec![result(&new, place("札幌市"))])?;
    let text = searched(&catalog)?;
    assert!(text.contains("札幌市") && !text.contains("鎌倉市"));
    Ok(())
}

/// The photo is refused, while the other one shows that the intake itself still works.
fn refuses(catalog: &Catalog, secret: &StoredAsset, other: &StoredAsset, why: &str) -> Test {
    assert!(!searched(catalog)?.contains("秘密"), "{why}");
    assert_eq!(offered(catalog, InsightKind::Text, 1)?, ["2"], "{why}");
    assert_eq!(progress(catalog, InsightKind::Text, 1)?, (1, 0, 0), "{why}");
    let results = vec![read(secret, "秘密の文字"), read(other, "看板")];
    assert_eq!(submit(catalog, results)?, (1, 1), "{why}");
    let text = searched(catalog)?;
    assert!(text.contains("看板") && !text.contains("秘密"), "{why}");
    Ok(())
}

#[test]
fn photos_that_may_not_be_shown_are_neither_offered_nor_accepted() -> Test {
    let (secret, other) = (photo(1), photo(2));
    let shown = || -> std::result::Result<Arc<Catalog>, Box<dyn std::error::Error>> {
        let catalog = library(&[secret.clone(), other.clone()])?;
        submit(&catalog, vec![read(&secret, "秘密の文字")])?;
        assert!(searched(&catalog)?.contains("秘密"));
        Ok(catalog)
    };
    for kind in [
        FenceKind::AppProtected,
        FenceKind::LiveHeld,
        FenceKind::ImmichVisibility,
    ] {
        let catalog = shown()?;
        catalog.write(|tx| tx.replace_fences("test", &[Fence::new(kind, &secret.key)]))?;
        refuses(&catalog, &secret, &other, &format!("{kind:?}"))?;
    }

    let catalog = shown()?;
    let mut locked = secret.clone();
    locked.immich_visibility = Some(ImmichVisibility::Locked);
    catalog.write(|tx| put(tx, &locked))?;
    let kept = catalog.read(|tx| {
        Ok(tx
            .db
            .query_row("SELECT count(*) FROM insight", [], |r| r.get::<_, i64>(0))?)
    })?;
    assert_eq!(kept, 0);
    refuses(&catalog, &locked, &other, "locked")
}

#[test]
fn only_photos_with_a_location_are_offered_for_a_place() -> Test {
    let (mut here, mut nowhere) = (photo(1), photo(2));
    (here.latitude, here.longitude) = (Some(35.), Some(139.));
    (nowhere.latitude, nowhere.longitude) = (None, None);
    let catalog = library(&[here, nowhere])?;
    assert_eq!(offered(&catalog, InsightKind::Place, 1)?, ["1"]);
    assert_eq!(progress(&catalog, InsightKind::Place, 1)?, (1, 0, 0));
    assert_eq!(offered(&catalog, InsightKind::Text, 1)?, ["1", "2"]);
    Ok(())
}

#[test]
fn findings_are_cut_to_what_is_kept_and_batches_are_bounded() -> Test {
    let long = InsightOutcome::Text {
        text: "写".repeat(10_000),
    };
    let InsightOutcome::Text { text: kept } = long.normalized() else {
        return Err("a text".into());
    };
    assert!(kept.len() <= 16 * 1024 && kept.len() > 16 * 1024 - 3);
    let person = |id: &str, name: &str| AssetPerson {
        id: id.into(),
        name: name.into(),
    };
    let people = InsightOutcome::People {
        people: vec![person("1", " "), person("2", "山田\n太郎")],
    };
    assert_eq!(
        people.normalized(),
        InsightOutcome::People {
            people: vec![person("2", "山田 太郎"), person("1", "")]
        }
    );
    let photo = photo(1);
    let catalog = library(std::slice::from_ref(&photo))?;
    let many = (0..257).map(|_| read(&photo, "")).collect();
    assert!(submit(&catalog, many).is_err());
    for limit in [0, 257] {
        let page = catalog.read(|tx| tx.pending_insights(InsightKind::Text, 1, None, limit));
        assert!(page.is_err());
    }
    Ok(())
}
