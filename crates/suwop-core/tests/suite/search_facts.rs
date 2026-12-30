use super::photo_conditions::{Library, before_the_grant, both, photo};
use suwop_core::{
    albums::{AlbumKey, AlbumPermissions},
    browser::BrowserOptions,
    domain::{AppleVisibility, Provider, ResourceRole, ScanAccess},
    metadata::{AssetMetadata, AssetPerson, MediaKind},
    query::*,
    session::SessionSnapshot,
};
use suwop_repository::{Upsert, insight::*};

type Test = Result<(), Box<dyn std::error::Error>>;

fn search(query: &str) -> BrowserOptions {
    BrowserOptions {
        query: query.into(),
        ..Default::default()
    }
}

fn told(word: &str) -> AssetMetadata {
    AssetMetadata {
        caption: Some(format!("{word}説明")),
        keywords: Some(vec![format!("{word}タグ")]),
        people: Some(vec![AssetPerson {
            id: word.into(),
            name: format!("{word}花子"),
        }]),
        city: Some(format!("{word}市")),
        camera_model: Some(format!("{word}カメラ")),
        ..Default::default()
    }
}

impl Library {
    fn find_in_picture(&self, name: &str, text: &str, scene: &str) -> Test {
        let asset = photo(name, 0.);
        let found = [
            InsightOutcome::Text { text: text.into() },
            InsightOutcome::Scene {
                labels: vec![],
                words: vec![scene.into()],
            },
        ];
        let results = found.map(|outcome| InsightResult {
            key: asset.key.clone(),
            revision: asset.revision.clone(),
            outcome,
        });
        let receipt = self
            .catalog
            .write(|tx| tx.submit_insights(1, results.to_vec()))?;
        assert_eq!(receipt.value.saved, 2);
        Ok(())
    }

    fn outline(
        &self,
        session: &SessionSnapshot,
        spec: &BrowserOptions,
    ) -> Result<SearchOutlineReply, StoreError> {
        let spec = spec.clone();
        self.catalog
            .read(|tx| SearchOutline { spec }.read(tx, session, 0))
    }

    fn fields(
        &self,
        session: &SessionSnapshot,
        query: &str,
    ) -> Result<Vec<(SearchField, u32)>, Box<dyn std::error::Error>> {
        let fields = self.outline(session, &search(query))?.fields;
        let fields = fields.ok_or("fields are counted outside of a scan")?;
        Ok(fields.into_iter().map(|f| (f.field, f.count)).collect())
    }

    fn checked_media(&self, session: &SessionSnapshot, spec: &BrowserOptions) -> Test {
        let media = self.outline(session, spec)?.media;
        let media = media.ok_or("kinds are counted outside of a scan")?;
        assert_ne!(media, [] as [MediaKindCount; 0]);
        for kind in [
            MediaKind::Photos,
            MediaKind::Videos,
            MediaKind::Screenshots,
            MediaKind::Panoramas,
        ] {
            let mut chosen = spec.clone();
            chosen.conditions.get_or_insert_default().kinds = vec![kind];
            let count = media.iter().find(|count| count.kind == kind);
            assert_eq!(
                count.map_or(0, |count| count.count as usize),
                self.shown(session, &chosen)?.len(),
                "{kind:?} {spec:?}"
            );
        }
        Ok(())
    }
}

#[test]
fn a_word_finds_every_field_and_tells_which_one() -> Test {
    use SearchField::*;
    let library = Library::new(&[photo("a1", 1.), photo("i1", 1.), photo("i2", 2.)])?;
    library.say("a1", told("林檎"))?;
    library.find_in_picture("a1", "林檎の領収書", "林檎畑")?;
    library.say("i2", told("蜜柑"))?;
    library.find_in_picture("i2", "蜜柑の領収書", "蜜柑畑")?;
    let open = both();
    for (word, field) in [
        ("説明", Description),
        ("たぐ", Keyword),
        ("花子", Person),
        ("市", Place),
        ("カメラ", Camera),
        ("領収書", RecognizedText),
        ("畑", Scene),
        ("jpg", Name),
    ] {
        assert_eq!(library.shown(&open, &search(word))?, ["a1", "i2"], "{word}");
        assert_eq!(library.fields(&open, word)?, [(field, 2)], "{word}");
        let closed = before_the_grant();
        let names = if field == Name {
            vec!["i1", "i2"]
        } else {
            vec!["i2"]
        };
        assert_eq!(library.shown(&closed, &search(word))?, names, "{word}");
        let count = u32::try_from(names.len())?;
        assert_eq!(library.fields(&closed, word)?, [(field, count)], "{word}");
        for word in [format!("林檎 {word}"), format!("林檎{word}")] {
            assert_eq!(library.shown(&closed, &search(&word))?, [""; 0], "{word}");
            assert_eq!(library.fields(&closed, &word)?, [], "{word}");
        }
    }
    let all = [
        Description,
        Keyword,
        Person,
        Place,
        RecognizedText,
        Scene,
        Camera,
    ];
    assert_eq!(library.fields(&open, "林檎")?, all.map(|field| (field, 1)));
    let combined = [(Description, 1), (Place, 1)];
    assert_eq!(library.fields(&open, "林檎市 林檎説明")?, combined);
    assert_eq!(library.fields(&open, "")?, []);
    assert_eq!(library.fields(&open, "\u{3}")?, []);
    assert_eq!(
        library.shown(&open, &search("\u{3} 見つからない"))?,
        [""; 0]
    );
    Ok(())
}

#[test]
fn words_for_kinds_stars_and_labels_find_photos_that_nobody_described() -> Test {
    let library = Library::new(&[
        photo("a1", 1.),
        photo("a2", 2.),
        photo("i3", 3.),
        photo("i4", 4.),
        photo("i5", 5.),
    ])?;
    let kind = |kind| AssetMetadata {
        kinds: vec![kind],
        ..Default::default()
    };
    library.say(
        "a1",
        AssetMetadata {
            rating: Some(5),
            is_edited: Some(true),
            ..kind(MediaKind::Screenshots)
        },
    )?;
    library.say("a2", kind(MediaKind::Portraits))?;
    library.say(
        "i3",
        AssetMetadata {
            rating: Some(4),
            ..Default::default()
        },
    )?;
    let i5 = photo("i5", 5.);
    let receipt = InsightResult {
        key: i5.key,
        revision: i5.revision,
        outcome: InsightOutcome::Scene {
            labels: vec![SceneLabel::Receipts],
            words: vec![],
        },
    };
    library
        .catalog
        .write(|tx| tx.submit_insights(1, vec![receipt]))?;
    for (query, open, closed) in [
        ("スクリーンショット", vec!["a1"], vec![]),
        ("スクリーンショット 編集済み", vec!["a1"], vec![]),
        ("ポートレート", vec!["a2"], vec![]),
        ("星4以上", vec!["a1", "i3"], vec!["i3"]),
        ("★5", vec!["a1"], vec![]),
        ("編集済み", vec!["a1"], vec![]),
        ("レシート", vec!["i5"], vec!["i5"]),
        ("領収書", vec!["i5"], vec!["i5"]),
        ("書類", vec![], vec![]),
        ("パノラマ", vec![], vec![]),
    ] {
        assert_eq!(library.shown(&both(), &search(query))?, open, "{query}");
        let shown = library.shown(&before_the_grant(), &search(query))?;
        assert_eq!(shown, closed, "{query}");
    }
    let scene = [(SearchField::Scene, 1)];
    assert_eq!(library.fields(&both(), "レシート")?, scene);
    Ok(())
}

#[test]
fn a_word_with_a_meaning_still_finds_every_photo_that_says_it() -> Test {
    let library = Library::new(&[
        photo("i1", 1.),
        photo("i2", 2.),
        photo("i3", 3.),
        photo("i4", 4.),
        photo("i5", 5.),
    ])?;
    for word in [
        "スクリーンショット",
        "パノラマ",
        "ループ",
        "gif",
        "編集済み",
        "星4",
        "★★★★",
        "星4以上",
        "書類",
        "レシート",
        "手書き",
    ] {
        let say = |caption: Option<String>, keyword: Option<String>| AssetMetadata {
            caption,
            keywords: Some(keyword.into_iter().collect()),
            ..Default::default()
        };
        library.say("i1", say(Some(format!("昔の{word}0枚")), None))?;
        library.say("i2", say(None, Some(format!("旅行/{word}"))))?;
        library.find_in_picture("i3", &format!("これは{word}です"), "机")?;
        library.catalog.write(|tx| {
            let scope = tx.scope(Provider::Immich, "immich")?;
            tx.put_album_scope(scope, ScanAccess::Full, &Vec::<String>::new())?;
            let title = format!("{word}集");
            let album = tx.put_album(scope, "a", 0, &title, &AlbumPermissions::default())?;
            tx.put_members(album, 0, &["i4".into()])
        })?;
        let shown = library.shown(&both(), &search(word))?;
        assert_eq!(shown, ["i1", "i2", "i3", "i4"], "{word}");
        let albums = library.outline(&both(), &search(word))?.albums;
        assert_eq!(albums.len(), 1, "{word}");
    }
    Ok(())
}

#[test]
fn printed_text_is_not_mistaken_for_a_date_or_a_kind() -> Test {
    let mut video = photo("i2", 700.);
    video.resources[0].role = ResourceRole::Video;
    let library = Library::new(&[photo("i1", 700.), video])?;
    library.find_in_picture("i1", "2023年11月 動画 冬 apple", "机")?;
    for query in ["2023年", "11月", "動画の2023年", "apple"] {
        assert_eq!(library.shown(&both(), &search(query))?, [""; 0], "{query}");
    }
    assert_eq!(library.shown(&both(), &search("動画"))?, ["i2"]);
    assert_eq!(library.shown(&both(), &search("机"))?, ["i1"]);
    Ok(())
}

#[test]
fn photos_that_may_not_be_shown_are_neither_found_nor_counted() -> Test {
    let library = Library::new(&[photo("a1", 1.), photo("i2", 2.), photo("i3", 3.)])?;
    for name in ["a1", "i2"] {
        library.say(
            name,
            AssetMetadata {
                kinds: vec![MediaKind::Screenshots],
                ..told("秘密")
            },
        )?;
        library.find_in_picture(name, "秘密の文字", "秘密の場面")?;
    }
    let open = both();
    let words = ["秘密", "文字", "場面", "カメラ"];
    for word in words {
        assert_eq!(library.shown(&open, &search(word))?, ["a1", "i2"]);
    }
    let mut hidden = photo("a1", 1.);
    hidden.apple_visibility = AppleVisibility::Hidden;
    library.catalog.write(|tx| {
        tx.fixture_block(&photo("i2", 2.).key, true, true)?;
        let scope = tx.scope(Provider::Apple, "apple")?;
        tx.upsert_assets(scope, &[hidden], Upsert::Verified)
    })?;
    for word in words {
        assert_eq!(library.shown(&open, &search(word))?, [""; 0]);
        assert_eq!(library.fields(&open, word)?, []);
    }
    let media = library.outline(&open, &search(""))?.media;
    let photos = MediaKindCount {
        kind: MediaKind::Photos,
        count: 1,
    };
    assert_eq!(media, Some(vec![photos]));
    Ok(())
}

#[test]
fn the_kinds_of_a_search_count_what_choosing_them_shows() -> Test {
    let mut video = photo("i4", 4.);
    video.resources[0].role = ResourceRole::Video;
    let library = Library::new(&[
        photo("a1", 1.),
        photo("i1", 1.),
        photo("i2", 2.),
        photo("i3", 3.),
        video,
    ])?;
    for (name, kinds) in [
        ("a1", vec![MediaKind::Screenshots]),
        ("i2", vec![MediaKind::Panoramas, MediaKind::Screenshots]),
        ("i3", vec![MediaKind::Panoramas]),
    ] {
        library.say(
            name,
            AssetMetadata {
                kinds,
                ..told("旅")
            },
        )?;
    }
    let album = AlbumKey {
        provider: Provider::Immich,
        scope: "immich".into(),
        album_id: "trip".into(),
    };
    library.catalog.write(|tx| {
        let scope = tx.scope(Provider::Immich, "immich")?;
        tx.put_album_scope(scope, ScanAccess::Full, &Vec::<String>::new())?;
        let id = tx.put_album(scope, "trip", 0, "旅行", &AlbumPermissions::default())?;
        tx.put_members(id, 0, &["i2".into(), "i1".into(), "i4".into()])
    })?;
    let tidy = PhotoConditions {
        hide_screenshots: Some(true),
        ..Default::default()
    };
    let panoramas = PhotoConditions {
        kinds: vec![MediaKind::Panoramas],
        ..Default::default()
    };
    for session in [both(), before_the_grant()] {
        for query in ["", "旅"] {
            for conditions in [None, Some(tidy.clone()), Some(panoramas.clone())] {
                let spec = BrowserOptions {
                    conditions,
                    ..search(query)
                };
                library.checked_media(&session, &spec)?;
            }
        }
    }
    let inside = BrowserOptions {
        source: Some(WindowSource::Album(album)),
        ..Default::default()
    };
    let media = library.outline(&both(), &inside)?.media.unwrap_or_default();
    let counts = media.iter().map(|kind| (kind.kind, kind.count));
    assert!(counts.eq([
        (MediaKind::Photos, 2),
        (MediaKind::Videos, 1),
        (MediaKind::Screenshots, 2),
        (MediaKind::Panoramas, 1)
    ]));
    Ok(())
}

#[test]
fn a_running_scan_finds_printed_text_of_the_photos_it_already_saw() -> Test {
    let library = Library::new(&[photo("a1", 1.), photo("a2", 2.)])?;
    for name in ["a1", "a2"] {
        library.find_in_picture(name, "合計", "机")?;
    }
    let closed = before_the_grant();
    let sum = search("合計");
    assert_eq!(library.shown(&closed, &sum)?, [""; 0]);
    library.catalog.write(|tx| {
        let scope = tx.scope(Provider::Apple, "apple")?;
        let scan = tx.begin_scan(scope)?;
        tx.scan_batch(scan, &[photo("a1", 1.)], &[])
    })?;
    assert_eq!(library.shown(&closed, &sum)?, ["a1"]);
    let outline = library.outline(&closed, &sum)?;
    assert_eq!((outline.media, outline.fields), (None, None));
    Ok(())
}
