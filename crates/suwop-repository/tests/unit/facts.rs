use crate::{
    fences::{Fence, FenceKind},
    fixture::CatalogFixture,
    metadata::*,
    model::*,
    tests::{asset, put, snapshot},
    *,
};
use std::sync::Arc;

type Test = std::result::Result<(), Box<dyn std::error::Error>>;

fn said(name: &str, added: f64) -> AssetMetadata {
    AssetMetadata {
        kinds: vec![MediaKind::Screenshots],
        is_edited: Some(true),
        added_at: Some(added),
        rating: Some(4),
        caption: Some(format!("{name}-caption")),
        keywords: Some(vec![format!("{name}-keyword")]),
        people: Some(vec![AssetPerson {
            id: "p".into(),
            name: format!("{name}-person"),
        }]),
        city: Some(format!("{name}-city")),
        camera_model: Some(format!("{name}-camera")),
        ..AssetMetadata::default()
    }
}

fn entry(asset: &StoredAsset, metadata: AssetMetadata) -> AssetMetadataEntry {
    AssetMetadataEntry {
        key: asset.key.clone(),
        metadata,
    }
}

/// An Apple photo and an Immich photo that are joined into one.
fn pair() -> std::result::Result<(Arc<Catalog>, StoredAsset, StoredAsset), CommitError> {
    let mut apple = asset(Provider::Apple, 1);
    apple.resources[0].sha1 = Some("a".repeat(40));
    let mut immich = asset(Provider::Immich, 1);
    immich.resources[0].sha1 = Some("a".repeat(40));
    let catalog = CatalogFixture::new()
        .snapshot(snapshot(apple.clone()))
        .snapshot(snapshot(immich.clone()))
        .build()?;
    Ok((catalog, apple, immich))
}

struct Row {
    flags: (i64, i64),
    added: (Option<f64>, Option<f64>),
    open: String,
    gated: String,
    facets: Vec<String>,
}

fn row(catalog: &Catalog) -> Result<Row> {
    catalog.read(|tx| {
        assert!(tx.matches_rebuild()?);
        let facets = tx
            .db
            .prepare("SELECT name FROM facet ORDER BY kind,name")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(tx.db.query_row(
            "SELECT flags,ungated_flags,added,ungated_added,text||coalesce(contents,''),
                 coalesce(ungated_text,text)||coalesce(ungated_contents,contents,'')
             FROM photo JOIN photo_text ON photo_id=id",
            [],
            |r| {
                Ok(Row {
                    flags: (r.get(0)?, r.get(1)?),
                    added: (r.get(2)?, r.get(3)?),
                    open: r.get(4)?,
                    gated: r.get(5)?,
                    facets,
                })
            },
        )?)
    })
}

#[test]
fn columns_read_before_the_apple_grant_never_hold_what_apple_said() -> Test {
    let (catalog, apple, immich) = pair()?;
    catalog.write(|tx| tx.put_metadata(&[entry(&apple, said("apple", 5.))]))?;
    let shown = row(&catalog)?;
    let bits = MediaKind::Screenshots.flag() | EDITED | rated(4);
    assert_eq!(shown.flags, (bits, 0));
    assert_eq!(shown.added, (Some(5.), None));
    for word in ["caption", "keyword", "person", "city", "camera"] {
        assert!(shown.open.contains(&format!("apple-{word}")), "{word}");
    }
    assert!(!shown.gated.contains("apple-"));
    assert_eq!(
        shown.facets,
        ["apple-keyword", "apple-person", "apple-city"]
    );

    catalog.write(|tx| tx.put_metadata(&[entry(&immich, said("immich", 9.))]))?;
    let shown = row(&catalog)?;
    assert_eq!(shown.flags, (bits, bits));
    assert_eq!(shown.added, (Some(5.), Some(9.)));
    assert!(shown.gated.contains("immich-camera") && !shown.gated.contains("apple-"));
    Ok(())
}

#[test]
fn changed_facts_reach_the_photo_and_repeated_ones_write_nothing() -> Test {
    let (catalog, _, immich) = pair()?;
    let first = catalog.write(|tx| tx.put_metadata(&[entry(&immich, said("one", 1.))]))?;
    let again = catalog.write(|tx| tx.put_metadata(&[entry(&immich, said("one", 1.))]))?;
    let Changes::Since(_, sets) = catalog.changes_since(first.seq) else {
        return Err("the change log is complete".into());
    };
    assert!(sets.iter().all(|set| set.photos.is_empty()));
    let next = catalog.write(|tx| tx.put_metadata(&[entry(&immich, said("two", 1.))]))?;
    let Changes::Since(_, sets) = catalog.changes_since(again.seq) else {
        return Err("the change log is complete".into());
    };
    assert!(sets.iter().any(|set| !set.photos.is_empty()));
    assert!(
        sets.iter()
            .all(|set| set.existing_assets == ExistingAssets::Untouched && !set.layout)
    );
    assert!(next.seq > first.seq);
    let shown = row(&catalog)?;
    assert!(shown.open.contains("two-caption") && !shown.open.contains("one-"));
    assert_eq!(shown.facets, ["two-keyword", "two-person", "two-city"]);
    Ok(())
}

fn with(id: &str, name: &str) -> AssetMetadata {
    AssetMetadata {
        people: Some(vec![AssetPerson {
            id: id.into(),
            name: name.into(),
        }]),
        ..AssetMetadata::default()
    }
}

fn people(catalog: &Catalog) -> Result<Vec<(String, String, String)>> {
    catalog.read(|tx| {
        assert!(tx.matches_rebuild()?);
        let mut query = tx
            .db
            .prepare("SELECT native_id,name,folded FROM facet ORDER BY kind,native_id")?;
        let rows = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
}

#[test]
fn the_name_of_a_person_follows_the_photo_that_was_read_last() -> Test {
    let (first, second) = (asset(Provider::Immich, 1), asset(Provider::Immich, 2));
    let mut both = snapshot(first.clone());
    both.assets.push(second.clone());
    let catalog = CatalogFixture::new().snapshot(both).build()?;
    let say = |asset, name| catalog.write(|tx| tx.put_metadata(&[entry(asset, with("p", name))]));
    let shown = |name: &str, folded: &str| -> Test {
        assert_eq!(
            people(&catalog)?,
            [("p".into(), name.into(), folded.into())]
        );
        Ok(())
    };
    let text = |id| {
        catalog.read(|tx| {
            let sql = "SELECT text||coalesce(contents,'') FROM photo_text WHERE photo_id=?";
            Ok(tx.db.query_row(sql, [id], |r| r.get::<_, String>(0))?)
        })
    };
    say(&first, " ")?;
    say(&second, "")?;
    shown("", "")?;
    assert!(!text(1)?.contains('\u{3}'));
    say(&first, "ハナコ")?;
    shown("ハナコ", "はなこ")?;
    assert!(text(1)?.contains("\u{3}はなこ\n") && !text(2)?.contains('\u{3}'));

    catalog.write(|tx| tx.recount_key(&second.key))?;
    shown("ハナコ", "はなこ")?;
    catalog
        .write(|tx| tx.replace_fences("t", &[Fence::new(FenceKind::AppProtected, &second.key)]))?;
    catalog.write(|tx| tx.replace_fences("t", &[]))?;
    shown("ハナコ", "はなこ")?;

    say(&second, "花")?;
    shown("花", "花")?;
    say(&second, "")?;
    shown("", "")?;
    Ok(())
}

#[test]
fn an_unnamed_person_of_a_photo_that_may_not_be_shown_is_forgotten() -> Test {
    for kind in [
        FenceKind::AppProtected,
        FenceKind::LiveHeld,
        FenceKind::ImmichVisibility,
    ] {
        let (catalog, _, immich) = pair()?;
        catalog.write(|tx| tx.put_metadata(&[entry(&immich, with("p", ""))]))?;
        assert_eq!(people(&catalog)?.len(), 1);
        catalog.write(|tx| tx.replace_fences("test", &[Fence::new(kind, &immich.key)]))?;
        assert!(people(&catalog)?.is_empty(), "{kind:?}");
    }
    let (catalog, mut apple, mut immich) = pair()?;
    catalog.write(|tx| {
        tx.put_metadata(&[entry(&apple, with("a", "")), entry(&immich, with("i", ""))])
    })?;
    assert_eq!(people(&catalog)?.len(), 2);
    apple.apple_visibility = AppleVisibility::Hidden;
    immich.immich_visibility = Some(ImmichVisibility::Locked);
    catalog.write(|tx| {
        put(tx, &apple)?;
        put(tx, &immich)
    })?;
    assert_eq!(people(&catalog)?.len(), 0);
    Ok(())
}

#[test]
fn photos_that_may_not_be_shown_lend_nothing_to_search() -> Test {
    for kind in [
        FenceKind::AppProtected,
        FenceKind::LiveHeld,
        FenceKind::ImmichVisibility,
    ] {
        let (catalog, _, immich) = pair()?;
        catalog.write(|tx| tx.put_metadata(&[entry(&immich, said("secret", 1.))]))?;
        assert!(row(&catalog)?.open.contains("secret-"));
        catalog.write(|tx| tx.replace_fences("test", &[Fence::new(kind, &immich.key)]))?;
        let shown = row(&catalog)?;
        assert!(!shown.open.contains("secret-"), "{kind:?}");
        assert_eq!((shown.flags, shown.facets.len()), ((0, 0), 0), "{kind:?}");
    }

    let (catalog, _, immich) = pair()?;
    catalog.write(|tx| {
        tx.put_metadata(&[entry(&immich, said("secret", 1.))])?;
        tx.replace_fences(
            "test",
            &[Fence::new(FenceKind::ImmichVisibility, &immich.key)],
        )?;
        tx.grant_key_presentation(&immich.key, true)
    })?;
    let shown = row(&catalog)?;
    assert!(shown.open.contains(&immich.name) && !shown.open.contains("secret-"));
    assert_eq!((shown.flags, shown.facets.len()), ((0, 0), 0));
    Ok(())
}

#[test]
fn hidden_apple_and_locked_immich_photos_keep_no_facts() -> Test {
    let (catalog, apple, immich) = pair()?;
    let kept = |catalog: &Catalog| {
        catalog.read(|tx| {
            Ok(tx
                .db
                .query_row("SELECT count(*) FROM asset_metadata", [], |r| {
                    r.get::<_, i64>(0)
                })?)
        })
    };
    catalog.write(|tx| tx.put_metadata(&[entry(&apple, said("secret", 1.))]))?;
    assert_eq!(kept(&catalog)?, 1);
    let mut hidden = apple.clone();
    hidden.apple_visibility = AppleVisibility::Hidden;
    catalog.write(|tx| {
        put(tx, &hidden)?;
        tx.put_metadata(&[entry(&hidden, said("secret", 1.))])
    })?;
    let mut locked = immich.clone();
    locked.immich_visibility = Some(ImmichVisibility::Locked);
    catalog.write(|tx| tx.put_metadata(&[entry(&immich, said("secret", 1.))]))?;
    assert_eq!(kept(&catalog)?, 1);
    catalog.write(|tx| put(tx, &locked))?;
    assert_eq!(kept(&catalog)?, 0);
    catalog.write(|tx| tx.put_metadata(&[entry(&locked, said("secret", 1.))]))?;
    assert_eq!(kept(&catalog)?, 0);
    assert!(!row(&catalog)?.open.contains("secret-"));
    Ok(())
}

#[test]
fn a_removed_photo_leaves_no_facets_behind() -> Test {
    let (catalog, apple, immich) = pair()?;
    catalog.write(|tx| {
        tx.put_metadata(&[
            entry(&apple, said("apple", 1.)),
            entry(&immich, said("immich", 1.)),
        ])
    })?;
    catalog.write(|tx| tx.remove_assets(std::slice::from_ref(&apple.key)))?;
    assert_eq!(
        row(&catalog)?.facets,
        ["immich-keyword", "immich-person", "immich-city"]
    );
    Ok(())
}

#[test]
fn findings_count_only_for_the_revision_they_looked_at() -> Test {
    let (catalog, _, mut immich) = pair()?;
    catalog.write(|tx| {
        tx.db.execute(
            "INSERT INTO insight SELECT analysis_id,0,analysis_revision,1,scope_id,0,?
             FROM asset WHERE native_id='1' AND scope_id=(SELECT id FROM scope WHERE provider=1)",
            [r#"{"type":"text","data":{"text":"合計 ¥980"}}"#],
        )?;
        tx.recount_key(&immich.key)
    })?;
    assert!(row(&catalog)?.open.contains("合計 ¥980"));
    immich.revision = "2".into();
    catalog.write(|tx| put(tx, &immich))?;
    assert!(!row(&catalog)?.open.contains("合計"));
    Ok(())
}

#[test]
fn an_edited_caption_leaves_the_other_facts_alone() -> Test {
    let (catalog, _, immich) = pair()?;
    catalog.write(|tx| tx.put_metadata(&[entry(&immich, said("old", 1.))]))?;
    catalog.write(|tx| tx.set_caption(&immich.key, "a new\u{2}\nline"))?;
    let shown = row(&catalog)?;
    assert!(shown.open.contains("\u{1}a new  line\n") && shown.open.contains("old-keyword"));
    assert!(!shown.open.contains("old-caption"));
    catalog.write(|tx| tx.set_description(&immich.key, Some("in the app")))?;
    assert!(row(&catalog)?.open.contains("\u{1}in the app a new"));
    catalog.write(|tx| tx.set_description(&immich.key, None))?;
    assert!(!row(&catalog)?.open.contains("in the app"));
    Ok(())
}

#[test]
fn a_copy_tells_findings_apart_from_what_was_not_analyzed() -> Test {
    let (catalog, _, immich) = pair()?;
    let told = || {
        catalog.read(|tx| {
            let members = tx.photo_members(1, true)?;
            let member = members.iter().find(|m| m.asset.key == immich.key);
            tx.copy_facts(member.ok_or(StoreError::Invalid)?)
        })
    };
    let find = |kind: i64, body: &str| {
        catalog.write(|tx| {
            tx.db.execute(
                "INSERT OR REPLACE INTO insight
                 SELECT analysis_id,?,analysis_revision,1,scope_id,0,? FROM asset
                 WHERE native_id='1' AND scope_id=(SELECT id FROM scope WHERE provider=1)",
                rusqlite::params![kind, body],
            )?;
            tx.recount_key(&immich.key)
        })
    };
    assert_eq!(told()?, Some(facts::CopyFacts::default()));

    find(0, r#"{"type":"text","data":{"text":" "}}"#)?;
    find(1, r#"{"type":"place","data":{"place":{}}}"#)?;
    find(2, r#"{"type":"scene","data":{"labels":[],"words":[]}}"#)?;
    find(3, r#"{"type":"people","data":{"people":[]}}"#)?;
    let empty = told()?.ok_or("a copy")?;
    assert_eq!(empty.has_recognized_text, Some(false));
    assert_eq!(empty.place, Some(insight::PlaceName::default()));
    assert_eq!((empty.labels, empty.people), (Some(vec![]), Some(vec![])));

    catalog.write(|tx| tx.put_metadata(&[entry(&immich, said("one", 1.))]))?;
    let named = told()?.ok_or("a copy")?;
    assert_eq!(
        named.place.and_then(|place| place.city).as_deref(),
        Some("one-city")
    );
    assert_eq!(named.people.map(|people| people.len()), Some(1));

    find(0, r#"{"type":"text","data":{"text":"合計"}}"#)?;
    find(1, r#"{"type":"place","data":{"place":{"city":"鎌倉市"}}}"#)?;
    find(
        2,
        r#"{"type":"scene","data":{"labels":["receipts"],"words":[]}}"#,
    )?;
    let found = told()?.ok_or("a copy")?;
    assert_eq!(found.has_recognized_text, Some(true));
    assert_eq!(found.labels, Some(vec![insight::SceneLabel::Receipts]));
    assert_eq!(
        found.place.and_then(|place| place.city).as_deref(),
        Some("鎌倉市")
    );
    Ok(())
}
